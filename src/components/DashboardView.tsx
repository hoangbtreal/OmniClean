import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "../tauri";

interface VolumeDto {
  volume_key: string;
  label: string;
  total_bytes: number;
  free_bytes: number;
  file_system: string;
  drive_kind?: string;
  has_complete_index?: boolean;
}

interface WslDistroDto {
  name: string;
  vhdx_path: string;
  size_gb: number;
}

interface CleanupRecordDto {
  id: number;
  session_id: string;
  timestamp: string;
  total_freed_bytes: number;
  items_count: number;
  category: string;
  details_json: string;
}

interface VaultBatchSummaryDto {
  batch_id: string;
  volume_key: string;
  state: string;
  totals: {
    items: number;
    bytes_reclaimable_on_purge: number;
  };
}

interface DashboardViewProps {
  onNavigate: (page: string) => void;
  onRunQuickClean: () => void;
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(
    units.length - 1,
    Math.floor(Math.log(bytes) / Math.log(1024))
  );
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function DashboardView({
  onNavigate,
  onRunQuickClean,
}: DashboardViewProps) {
  const [volumes, setVolumes] = useState<VolumeDto[]>([]);
  const [wslDistros, setWslDistros] = useState<WslDistroDto[]>([]);
  const [auditLogs, setAuditLogs] = useState<CleanupRecordDto[]>([]);
  const [vaultBatches, setVaultBatches] = useState<VaultBatchSummaryDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadWarnings, setLoadWarnings] = useState<string[]>([]);

  const loadDashboardData = useCallback(() => {
    let active = true;
    setLoading(true);
    setLoadWarnings([]);

    Promise.allSettled([
      invoke<VolumeDto[]>("dupx_volumes"),
      invoke<WslDistroDto[]>("scan_wsl_distros"),
      invoke<CleanupRecordDto[]>("get_cleanup_audit_history", { limit: 5 }),
      invoke<VaultBatchSummaryDto[]>("action_list_batches", { volume: null }),
    ]).then(([volRes, wslRes, logRes, batchRes]) => {
      if (!active) return;
      const warnings: string[] = [];

      if (volRes.status === "fulfilled" && Array.isArray(volRes.value)) {
        setVolumes(volRes.value);
      } else if (volRes.status === "rejected") {
        warnings.push("Không thể đọc danh sách ổ đĩa (dupx_volumes).");
      }

      if (wslRes.status === "fulfilled" && Array.isArray(wslRes.value)) {
        setWslDistros(wslRes.value);
      } else if (wslRes.status === "rejected") {
        warnings.push("Không thể quét WSL2 distros.");
      }

      if (logRes.status === "fulfilled" && Array.isArray(logRes.value)) {
        setAuditLogs(logRes.value);
      } else if (logRes.status === "rejected") {
        warnings.push("Không thể tải lịch sử dọn dẹp.");
      }

      if (batchRes.status === "fulfilled" && Array.isArray(batchRes.value)) {
        setVaultBatches(batchRes.value);
      }

      setLoadWarnings(warnings);
      setLoading(false);
    });

    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    return loadDashboardData();
  }, [loadDashboardData]);

  const stats = useMemo(() => {
    const totalBytes = volumes.reduce((acc, v) => acc + (v.total_bytes || 0), 0);
    const freeBytes = volumes.reduce((acc, v) => acc + (v.free_bytes || 0), 0);
    const usedBytes = Math.max(0, totalBytes - freeBytes);
    const totalFreedBytes = auditLogs.reduce(
      (acc, r) => acc + (r.total_freed_bytes || 0),
      0
    );
    const indexedCount = volumes.filter((v) => v.has_complete_index).length;
    const undoableBatches = vaultBatches.filter(
      (b) => b.state === "committed" || b.state === "partially_restored"
    );
    const vaultBytes = undoableBatches.reduce(
      (acc, b) => acc + (b.totals?.bytes_reclaimable_on_purge || 0),
      0
    );

    const sysVol =
      volumes.find((v) => v.volume_key.toUpperCase().startsWith("C")) ||
      volumes[0];
    const sysUsedPct =
      sysVol && sysVol.total_bytes > 0
        ? ((sysVol.total_bytes - sysVol.free_bytes) / sysVol.total_bytes) * 100
        : 45;

    const wslTotalGb = wslDistros.reduce((acc, d) => acc + (d.size_gb || 0), 0);
    const wslPenalty = Math.min(14, wslTotalGb * 0.25);
    const score = Math.max(
      15,
      Math.min(99, Math.round(100 - sysUsedPct * 0.42 - wslPenalty))
    );

    let statusLabel = "Hoàn hảo";
    let statusColor = "var(--success)";
    if (score < 50) {
      statusLabel = "Nguy cấp — Cần dọn ngay";
      statusColor = "var(--danger)";
    } else if (score < 70) {
      statusLabel = "Cần tối ưu dung lượng";
      statusColor = "var(--warning)";
    } else if (score < 85) {
      statusLabel = "Ổn định & Khỏe mạnh";
      statusColor = "var(--accent-primary)";
    }

    return {
      totalBytes,
      freeBytes,
      usedBytes,
      totalFreedBytes,
      indexedCount,
      undoableCount: undoableBatches.length,
      vaultBytes,
      wslTotalGb,
      score,
      statusLabel,
      statusColor,
    };
  }, [volumes, wslDistros, auditLogs, vaultBatches]);

  const ringRadius = 46;
  const ringCirc = 2 * Math.PI * ringRadius;
  const ringOffset = ringCirc - (stats.score / 100) * ringCirc;

  const quickActions = [
    {
      id: "smart_clean",
      icon: "🧹",
      title: "Dọn Thông Minh & Trình Duyệt",
      desc: "Cache hệ thống, trình duyệt & tệp tạm. Xem trước kế hoạch trước khi chuyển vào Vault.",
      badge: "An toàn",
      undoNote: "Vault (Hoàn tác được)",
    },
    {
      id: "duplicates",
      icon: "🪞",
      title: "Lọc Trùng BLAKE3 Đa Ổ",
      desc: "Đối chiếu tệp & thư mục trùng 100%. Kiểm tra precondition bản giữ lại trước khi xóa.",
      badge: "Cần xem xét",
      undoNote: "Vault từng ổ (Hoàn tác được)",
    },
    {
      id: "dev_clean",
      icon: "🛠️",
      title: "Dọn Rác Lập Trình & Mồ Côi",
      desc: "Phân tích node_modules, target/, __pycache__ kèm cảnh báo trạng thái Git.",
      badge: "Cần xem xét",
      undoNote: "Vault / Tái tạo lại qua CLI",
    },
    {
      id: "wsl",
      icon: "🐧",
      title: "Tối Ưu WSL2 & Gỡ Ứng Dụng",
      desc: "Thu gọn ext4.vhdx hoặc gỡ ứng dụng & truy quét tàn dư Registry / AppData.",
      badge: "Tác động cao",
      undoNote: "Có bước xác nhận riêng",
    },
  ];

  const secondaryModules = [
    { id: "orphan", icon: "🧬", label: "Tệp Mồ Côi Vibe Code" },
    { id: "disk_tree", icon: "🌳", label: "Cây Dung Lượng" },
    { id: "apps", icon: "📦", label: "Gỡ Cài Đặt Sâu" },
    { id: "startup", icon: "🚀", label: "Khởi Động & Menu" },
    { id: "history", icon: "🛡️", label: "Kho Cách Ly & Hoàn Tác" },
  ];

  const safetyShields = [
    {
      title: "Xem trước Dry-Run (TTL 10 phút)",
      detail: "Kiểm tra danh sách, cảnh báo và dung lượng ước tính trước khi thực thi",
    },
    {
      title: "Kho Cách Ly S04 — Hoàn Tác An Toàn",
      detail: "Không ghi đè tệp đích khi khôi phục; tự gắn hậu tố (khôi phục)",
    },
    {
      title: "Precondition & Hardlink Guard",
      detail: "Loại trừ hardlink khỏi ước tính thu hồi; dừng nếu bản giữ lại bị thay đổi",
    },
    {
      title: "Xác Nhận Hai Lớp Khi Xóa Vĩnh Viễn",
      detail: "Purge chỉ thực hiện trong biên thư mục Vault và bắt buộc xác nhận rõ ràng",
    },
  ];

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
      {loadWarnings.length > 0 && (
        <div
          role="alert"
          style={{
            backgroundColor: "var(--warning-bg)",
            border: "1px solid var(--warning)",
            borderRadius: "10px",
            padding: "10px 14px",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            gap: "12px",
            flexWrap: "wrap",
            fontSize: "12.5px",
            color: "var(--text-primary)",
          }}
        >
          <div>
            <strong>⚠️ Một số dữ liệu hệ thống chưa tải được:</strong>{" "}
            {loadWarnings.join(" ")}
          </div>
          <button
            type="button"
            onClick={loadDashboardData}
            style={{
              padding: "5px 12px",
              borderRadius: "6px",
              border: "1px solid var(--warning)",
              backgroundColor: "var(--bg-surface)",
              color: "var(--text-primary)",
              fontWeight: 600,
              fontSize: "12px",
              cursor: "pointer",
            }}
          >
            ↻ Thử lại
          </button>
        </div>
      )}

      {/* 1. HERO MISSION CONTROL (Phương án A + B) */}
      <div
        style={{
          backgroundColor: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
          borderRadius: "14px",
          padding: "20px 24px",
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          gap: "24px",
          flexWrap: "wrap",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: "20px", flexWrap: "wrap" }}>
          {/* Health Score Ring */}
          <div
            aria-label={`Điểm sức khỏe lưu trữ ${stats.score} trên 100`}
            style={{ position: "relative", width: "112px", height: "112px", flexShrink: 0 }}
          >
            <svg width="112" height="112" viewBox="0 0 112 112" aria-hidden="true">
              <circle
                cx="56"
                cy="56"
                r={ringRadius}
                fill="none"
                stroke="var(--border-subtle)"
                strokeWidth="10"
              />
              <circle
                cx="56"
                cy="56"
                r={ringRadius}
                fill="none"
                stroke={stats.statusColor}
                strokeWidth="10"
                strokeLinecap="round"
                strokeDasharray={ringCirc}
                strokeDashoffset={ringOffset}
                transform="rotate(-90 56 56)"
                style={{ transition: "stroke-dashoffset 0.5s ease" }}
              />
            </svg>
            <div
              style={{
                position: "absolute",
                inset: 0,
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <span
                style={{
                  fontSize: "24px",
                  fontWeight: 800,
                  color: "var(--text-primary)",
                  lineHeight: 1,
                }}
              >
                {stats.score}
              </span>
              <span
                style={{
                  fontSize: "10px",
                  fontWeight: 600,
                  color: "var(--text-muted)",
                  marginTop: "3px",
                  textTransform: "uppercase",
                }}
              >
                Health
              </span>
            </div>
          </div>

          <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
            <div style={{ display: "flex", alignItems: "center", gap: "10px", flexWrap: "wrap" }}>
              <h2
                style={{
                  fontSize: "18px",
                  fontWeight: 800,
                  margin: 0,
                  color: "var(--text-primary)",
                }}
              >
                Trung Tâm Điều Hành Omniclean
              </h2>
              <span
                style={{
                  fontSize: "11px",
                  fontWeight: 700,
                  padding: "3px 10px",
                  borderRadius: "999px",
                  backgroundColor: "var(--bg-surface-hover)",
                  border: `1px solid ${stats.statusColor}`,
                  color: stats.statusColor,
                }}
              >
                {stats.statusLabel}
              </span>
            </div>
            <p
              style={{
                fontSize: "12.5px",
                color: "var(--text-secondary)",
                margin: 0,
                maxWidth: "580px",
              }}
            >
              Quy trình 3 bước an toàn: Lập chỉ mục & Quét → Xem trước kế hoạch & Cảnh báo → Thực thi vào Kho Cách Ly (hoàn tác được).
            </p>
            <div style={{ display: "flex", gap: "18px", flexWrap: "wrap", marginTop: "4px" }}>
              <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
                Tổng dung lượng:{" "}
                <strong style={{ color: "var(--text-primary)" }}>
                  {volumes.length > 0 ? formatBytes(stats.totalBytes) : "Chưa có dữ liệu"}
                </strong>
              </div>
              <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
                Còn trống:{" "}
                <strong style={{ color: "var(--success)" }}>
                  {volumes.length > 0 ? formatBytes(stats.freeBytes) : "—"}
                </strong>
              </div>
              <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
                Đã giải phóng thực tế:{" "}
                <strong style={{ color: "var(--accent-primary)" }}>
                  {formatBytes(stats.totalFreedBytes)}
                </strong>
              </div>
              <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
                Kho Hoàn Tác:{" "}
                <strong style={{ color: "var(--warning)" }}>
                  {stats.undoableCount} lô ({formatBytes(stats.vaultBytes)})
                </strong>
              </div>
            </div>
          </div>
        </div>

        {/* Hero CTAs */}
        <div style={{ display: "flex", gap: "10px", flexWrap: "wrap" }}>
          <button
            type="button"
            onClick={onRunQuickClean}
            style={{
              padding: "10px 18px",
              borderRadius: "8px",
              border: "none",
              backgroundColor: "var(--accent-primary)",
              color: "#ffffff",
              fontWeight: 700,
              fontSize: "13px",
              cursor: "pointer",
              display: "flex",
              alignItems: "center",
              gap: "8px",
            }}
          >
            <span aria-hidden="true">⚡</span>
            <span>Quét Thông Minh (Xem Trước)</span>
          </button>
          <button
            type="button"
            onClick={() => onNavigate("history")}
            style={{
              padding: "10px 14px",
              borderRadius: "8px",
              border: "1px solid var(--border-subtle)",
              backgroundColor: "var(--bg-surface-hover)",
              color: "var(--text-primary)",
              fontWeight: 600,
              fontSize: "12.5px",
              cursor: "pointer",
            }}
          >
            🛡️ Kho Cách Ly ({stats.undoableCount})
          </button>
        </div>
      </div>

      {/* 2. MULTI-VOLUME, INDEX STATUS & WSL2 MONITOR */}
      <div
        style={{
          backgroundColor: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
          borderRadius: "14px",
          padding: "18px 20px",
          display: "flex",
          flexDirection: "column",
          gap: "12px",
        }}
      >
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "8px" }}>
          <h3 style={{ fontSize: "14px", fontWeight: 700, margin: 0, color: "var(--text-primary)" }}>
            💾 Ổ Đĩa, Trạng Thái Chỉ Mục & WSL2 ({volumes.length} ổ · {stats.indexedCount}/{volumes.length} đã lập chỉ mục
            {wslDistros.length > 0 ? ` · ${wslDistros.length} WSL2` : ""})
          </h3>
          <button
            type="button"
            onClick={() => onNavigate("disk_tree")}
            style={{
              fontSize: "12px",
              fontWeight: 600,
              color: "var(--accent-primary)",
              background: "transparent",
              border: "none",
              cursor: "pointer",
              padding: "4px 6px",
            }}
          >
            Khởi tạo / Làm mới chỉ mục →
          </button>
        </div>

        {loading ? (
          <div style={{ fontSize: "12.5px", color: "var(--text-muted)", padding: "8px 0" }}>
            Đang đọc thông số ổ đĩa, trạng thái chỉ mục và WSL2...
          </div>
        ) : volumes.length === 0 && wslDistros.length === 0 ? (
          <div style={{ fontSize: "12.5px", color: "var(--text-muted)", padding: "8px 0" }}>
            Chưa ghi nhận ổ đĩa hoặc distro WSL2 nào. Hãy mở bằng ứng dụng Desktop Tauri hoặc bấm "Thử lại".
          </div>
        ) : (
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fill, minmax(235px, 1fr))",
              gap: "12px",
            }}
          >
            {volumes.map((v) => {
              const used = Math.max(0, v.total_bytes - v.free_bytes);
              const pct = v.total_bytes > 0 ? Math.round((used / v.total_bytes) * 100) : 0;
              const barColor =
                pct >= 90
                  ? "var(--danger)"
                  : pct >= 75
                  ? "var(--warning)"
                  : "var(--accent-primary)";
              return (
                <button
                  key={v.volume_key}
                  type="button"
                  onClick={() => onNavigate("disk_tree")}
                  aria-label={`Ổ ${v.volume_key}, đã dùng ${pct}%, ${v.has_complete_index ? "đã lập chỉ mục" : "chưa lập chỉ mục"}`}
                  style={{
                    textAlign: "left",
                    backgroundColor: "var(--bg-app)",
                    border: "1px solid var(--border-subtle)",
                    borderRadius: "10px",
                    padding: "12px 14px",
                    cursor: "pointer",
                    display: "flex",
                    flexDirection: "column",
                    gap: "8px",
                  }}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%", gap: "6px" }}>
                    <span style={{ fontSize: "13px", fontWeight: 700, color: "var(--text-primary)" }}>
                      💽 {v.volume_key} {v.label ? `(${v.label})` : ""}
                    </span>
                    <span
                      style={{
                        fontSize: "10.5px",
                        fontWeight: 700,
                        padding: "2px 6px",
                        borderRadius: "4px",
                        backgroundColor: v.has_complete_index ? "var(--success-bg)" : "var(--bg-surface)",
                        border: `1px solid ${v.has_complete_index ? "var(--success)" : "var(--border-subtle)"}`,
                        color: v.has_complete_index ? "var(--success)" : "var(--text-muted)",
                      }}
                    >
                      {v.has_complete_index ? "Đã chỉ mục" : "Chưa chỉ mục"}
                    </span>
                  </div>
                  <div
                    style={{
                      height: "7px",
                      width: "100%",
                      borderRadius: "999px",
                      backgroundColor: "var(--border-subtle)",
                      overflow: "hidden",
                    }}
                  >
                    <div
                      style={{
                        height: "100%",
                        width: `${Math.min(100, pct)}%`,
                        backgroundColor: barColor,
                        borderRadius: "999px",
                      }}
                    />
                  </div>
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      width: "100%",
                      fontSize: "11.5px",
                      color: "var(--text-secondary)",
                    }}
                  >
                    <span>
                      Đã dùng {formatBytes(used)} ({pct}%)
                    </span>
                    <strong style={{ color: "var(--text-primary)" }}>
                      Trống {formatBytes(v.free_bytes)}
                    </strong>
                  </div>
                </button>
              );
            })}

            {wslDistros.map((d) => (
              <button
                key={d.name}
                type="button"
                onClick={() => onNavigate("wsl")}
                title={d.vhdx_path}
                aria-label={`WSL2 ${d.name}, dung lượng VHDX ${d.size_gb.toFixed(1)} GB`}
                style={{
                  textAlign: "left",
                  backgroundColor: "var(--bg-app)",
                  border: "1px solid var(--border-subtle)",
                  borderRadius: "10px",
                  padding: "12px 14px",
                  cursor: "pointer",
                  display: "flex",
                  flexDirection: "column",
                  gap: "8px",
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%" }}>
                  <span style={{ fontSize: "13px", fontWeight: 700, color: "var(--text-primary)" }}>
                    🐧 WSL2: {d.name}
                  </span>
                  <span
                    style={{
                      fontSize: "10.5px",
                      fontWeight: 700,
                      padding: "2px 6px",
                      borderRadius: "4px",
                      backgroundColor: "var(--bg-surface)",
                      border: "1px solid var(--accent-primary)",
                      color: "var(--accent-primary)",
                    }}
                  >
                    VHDX
                  </span>
                </div>
                <div
                  style={{
                    fontSize: "11px",
                    color: "var(--text-muted)",
                    whiteSpace: "nowrap",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    width: "100%",
                  }}
                >
                  {d.vhdx_path}
                </div>
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    width: "100%",
                    fontSize: "11.5px",
                    color: "var(--text-secondary)",
                  }}
                >
                  <span>Đĩa ảo Linux</span>
                  <strong style={{ color: "var(--warning)" }}>
                    {d.size_gb.toFixed(1)} GB
                  </strong>
                </div>
              </button>
            ))}
          </div>
        )}
      </div>

      {/* 3. QUICK ACTION MATRIX (Bento + Risk/Undo Metadata) */}
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "repeat(auto-fit, minmax(230px, 1fr))",
          gap: "12px",
        }}
      >
        {quickActions.map((act) => (
          <button
            key={act.id}
            type="button"
            onClick={() => onNavigate(act.id)}
            style={{
              textAlign: "left",
              backgroundColor: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              borderRadius: "12px",
              padding: "16px",
              cursor: "pointer",
              display: "flex",
              flexDirection: "column",
              gap: "8px",
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%" }}>
              <span style={{ fontSize: "20px" }} aria-hidden="true">{act.icon}</span>
              <span
                style={{
                  fontSize: "10.5px",
                  fontWeight: 700,
                  padding: "2px 8px",
                  borderRadius: "999px",
                  backgroundColor: "var(--bg-surface-hover)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--accent-primary)",
                }}
              >
                {act.badge}
              </span>
            </div>
            <div style={{ fontSize: "13.5px", fontWeight: 700, color: "var(--text-primary)" }}>
              {act.title}
            </div>
            <div style={{ fontSize: "12px", color: "var(--text-secondary)", lineHeight: 1.45, flex: 1 }}>
              {act.desc}
            </div>
            <div style={{ fontSize: "11px", fontWeight: 600, color: "var(--success)" }}>
              ↩ {act.undoNote}
            </div>
          </button>
        ))}
      </div>

      {/* Secondary Module Shortcuts */}
      <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
        {secondaryModules.map((m) => (
          <button
            key={m.id}
            type="button"
            onClick={() => onNavigate(m.id)}
            style={{
              padding: "7px 12px",
              borderRadius: "8px",
              border: "1px solid var(--border-subtle)",
              backgroundColor: "var(--bg-surface)",
              color: "var(--text-primary)",
              fontSize: "12px",
              fontWeight: 600,
              cursor: "pointer",
              display: "flex",
              alignItems: "center",
              gap: "6px",
            }}
          >
            <span aria-hidden="true">{m.icon}</span>
            <span>{m.label}</span>
          </button>
        ))}
      </div>

      {/* 4. RECENT AUDIT LOG & SAFETY SHIELD */}
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "repeat(auto-fit, minmax(300px, 1fr))",
          gap: "14px",
        }}
      >
        <div
          style={{
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            borderRadius: "12px",
            padding: "16px 18px",
            display: "flex",
            flexDirection: "column",
            gap: "10px",
          }}
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <h4 style={{ margin: 0, fontSize: "13.5px", fontWeight: 700, color: "var(--text-primary)" }}>
              📜 Lịch Sử Giải Phóng Thực Tế
            </h4>
            <button
              type="button"
              onClick={() => onNavigate("history")}
              style={{
                fontSize: "11.5px",
                fontWeight: 600,
                color: "var(--accent-primary)",
                background: "transparent",
                border: "none",
                cursor: "pointer",
              }}
            >
              Mở Kho Hoàn Tác →
            </button>
          </div>
          {auditLogs.length === 0 ? (
            <div style={{ fontSize: "12px", color: "var(--text-muted)", padding: "8px 0" }}>
              Chưa có phiên dọn dẹp nào được ghi nhận. Bấm "Quét Thông Minh (Xem Trước)" để kiểm tra trước khi xóa.
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
              {auditLogs.map((log) => (
                <div
                  key={log.id}
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    padding: "8px 10px",
                    borderRadius: "8px",
                    backgroundColor: "var(--bg-app)",
                    border: "1px solid var(--border-subtle)",
                    fontSize: "12px",
                  }}
                >
                  <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                    <strong style={{ color: "var(--text-primary)" }}>{log.category}</strong>
                    <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                      {log.items_count} mục · {log.timestamp}
                    </span>
                  </div>
                  <span style={{ fontWeight: 700, color: "var(--success)" }}>
                    +{formatBytes(log.total_freed_bytes)}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>

        <div
          style={{
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            borderRadius: "12px",
            padding: "16px 18px",
            display: "flex",
            flexDirection: "column",
            gap: "10px",
          }}
        >
          <h4 style={{ margin: 0, fontSize: "13.5px", fontWeight: 700, color: "var(--text-primary)" }}>
            🛡️ Cam Kết An Toàn & Hoàn Tác (S04)
          </h4>
          <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
            {safetyShields.map((s) => (
              <div
                key={s.title}
                style={{
                  display: "flex",
                  alignItems: "flex-start",
                  gap: "10px",
                  padding: "8px 10px",
                  borderRadius: "8px",
                  backgroundColor: "var(--bg-app)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <span style={{ color: "var(--success)", fontWeight: 800, fontSize: "13px" }} aria-hidden="true">
                  ✓
                </span>
                <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                  <span style={{ fontSize: "12px", fontWeight: 700, color: "var(--text-primary)" }}>
                    {s.title}
                  </span>
                  <span style={{ fontSize: "11px", color: "var(--text-secondary)" }}>
                    {s.detail}
                  </span>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
