import { useEffect, useMemo, useState } from "react";

export interface CleanupPlanItem {
  seq: number;
  path: string;
  is_dir: boolean;
  backend: string;
  size_bytes: number;
  file_count: number;
}

export interface CleanupPlanWarning {
  level: string;
  path: string;
  message: string;
  code: string;
}

export interface CleanupPlanBlocked {
  path: string;
  reason: string;
  code: string;
}

export interface CleanupPlanDto {
  plan_id: string;
  plan_hash: string;
  expires_at: number;
  kind: string;
  volume_key: string;
  items: CleanupPlanItem[];
  totals: {
    items: number;
    files: number;
    dirs: number;
    bytes_moved: number;
    bytes_reclaimable_on_purge: number;
  };
  warnings: CleanupPlanWarning[];
  blocked: CleanupPlanBlocked[];
}

interface CleanupPlanModalProps {
  plans: CleanupPlanDto[];
  executing: boolean;
  onCancel: () => void;
  onConfirmExecute: () => void;
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function CleanupPlanModal({
  plans,
  executing,
  onCancel,
  onConfirmExecute,
}: CleanupPlanModalProps) {
  const [confirmed, setConfirmed] = useState(false);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !executing) {
        onCancel();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [executing, onCancel]);

  const summary = useMemo(() => {
    let totalFiles = 0;
    let totalEstimatedBytes = 0;
    let totalWarnings = 0;
    let totalBlocked = 0;
    const backends = new Set<string>();

    for (const p of plans) {
      totalFiles += p.totals.files;
      totalEstimatedBytes += p.totals.bytes_moved;
      totalWarnings += p.warnings.length;
      totalBlocked += p.blocked.length;
      for (const it of p.items) {
        backends.add(it.backend);
      }
    }

    const minExpire = Math.min(...plans.map((p) => p.expires_at));
    const remainSec = Math.max(0, minExpire - Math.floor(Date.now() / 1000));
    const isExpired = remainSec <= 0;

    return {
      totalFiles,
      totalEstimatedBytes,
      totalWarnings,
      totalBlocked,
      backends: Array.from(backends),
      remainMin: Math.floor(remainSec / 60),
      remainSecMod: remainSec % 60,
      isExpired,
    };
  }, [plans]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="cleanup-plan-modal-title"
      style={{
        position: "fixed",
        inset: 0,
        backgroundColor: "rgba(0,0,0,0.68)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        zIndex: 10000,
        padding: "16px",
      }}
    >
      <div
        style={{
          width: "min(920px, 100%)",
          maxHeight: "88vh",
          backgroundColor: "var(--bg-surface)",
          borderRadius: "12px",
          border: "1px solid var(--border-default)",
          display: "flex",
          flexDirection: "column",
          overflow: "hidden",
          boxShadow: "0 20px 45px rgba(0,0,0,0.5)",
        }}
      >
        {/* Header + 3-Step Indicator (Phương án B) */}
        <div
          style={{
            padding: "16px 20px",
            borderBottom: "1px solid var(--border-subtle)",
            display: "flex",
            flexDirection: "column",
            gap: "10px",
          }}
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px" }}>
            <div>
              <h3
                id="cleanup-plan-modal-title"
                style={{ margin: 0, fontWeight: 700, fontSize: "16px", color: "var(--text-primary)" }}
              >
                📋 Xem Trước Kế Hoạch Dọn Dẹp (Dry-Run S04)
              </h3>
              <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                {plans.length} kế hoạch theo từng ổ đĩa · Cấm chuyển chép chéo ổ ·{" "}
                <strong style={{ color: summary.isExpired ? "var(--danger)" : "var(--text-primary)" }}>
                  {summary.isExpired
                    ? "Kế hoạch đã hết hạn (TTL 10 phút) — vui lòng lập lại"
                    : `Hiệu lực còn ${summary.remainMin}m ${summary.remainSecMod}s`}
                </strong>
              </div>
            </div>
            <button
              type="button"
              onClick={onCancel}
              disabled={executing}
              aria-label="Đóng hộp thoại xem trước kế hoạch"
              style={{
                background: "none",
                border: "1px solid var(--border-subtle)",
                borderRadius: "6px",
                padding: "4px 10px",
                fontSize: "15px",
                color: "var(--text-muted)",
                cursor: executing ? "not-allowed" : "pointer",
              }}
            >
              ✕
            </button>
          </div>

          <div style={{ display: "flex", gap: "8px", flexWrap: "wrap", fontSize: "11.5px" }}>
            <span style={{ padding: "3px 10px", borderRadius: "999px", backgroundColor: "var(--accent-subtle)", color: "var(--accent-primary)", fontWeight: 700 }}>
              1. Kiểm tra mục & Cảnh báo
            </span>
            <span style={{ padding: "3px 10px", borderRadius: "999px", backgroundColor: "var(--accent-subtle)", color: "var(--accent-primary)", fontWeight: 700 }}>
              2. Phương thức & Cam kết hoàn tác
            </span>
            <span style={{ padding: "3px 10px", borderRadius: "999px", backgroundColor: "var(--bg-app)", color: "var(--text-muted)" }}>
              3. Thực thi vào Vault
            </span>
          </div>
        </div>

        {/* Split Body (Phương án A) */}
        <div
          style={{
            padding: "16px 20px",
            overflowY: "auto",
            flex: 1,
            display: "grid",
            gridTemplateColumns: "minmax(0, 1.45fr) minmax(260px, 1fr)",
            gap: "16px",
          }}
        >
          {/* Left: Per-volume items, warnings & blocked */}
          <div style={{ display: "flex", flexDirection: "column", gap: "12px", minWidth: 0 }}>
            {plans.map((plan) => (
              <div
                key={plan.plan_id}
                style={{
                  padding: "12px 14px",
                  backgroundColor: "var(--bg-app)",
                  borderRadius: "8px",
                  border: "1px solid var(--border-subtle)",
                  display: "flex",
                  flexDirection: "column",
                  gap: "8px",
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                    <span
                      style={{
                        fontWeight: 700,
                        fontSize: "12.5px",
                        padding: "2px 8px",
                        backgroundColor: "var(--accent-primary)",
                        color: "#fff",
                        borderRadius: "4px",
                      }}
                    >
                      Ổ {plan.volume_key}
                    </span>
                    <span style={{ fontSize: "12.5px", fontWeight: 600, color: "var(--text-primary)" }}>
                      {plan.totals.files} tệp · Ước tính {formatBytes(plan.totals.bytes_moved)}
                    </span>
                  </div>
                  <span style={{ fontSize: "11px", color: "var(--text-muted)", fontFamily: "monospace" }}>
                    {plan.plan_id.slice(0, 8)}
                  </span>
                </div>

                {plan.warnings.length > 0 && (
                  <div
                    style={{
                      padding: "8px 10px",
                      borderRadius: "6px",
                      backgroundColor: "var(--warning-bg)",
                      border: "1px solid var(--warning)",
                      fontSize: "11.5px",
                      color: "var(--text-primary)",
                    }}
                  >
                    <strong>⚠️ Cảnh báo Safety Guard ({plan.warnings.length}):</strong>
                    {plan.warnings.slice(0, 3).map((w, i) => (
                      <div key={i} style={{ marginTop: "2px" }}>
                        [{w.code}] {w.message}
                      </div>
                    ))}
                  </div>
                )}

                {plan.blocked.length > 0 && (
                  <div
                    style={{
                      padding: "8px 10px",
                      borderRadius: "6px",
                      backgroundColor: "var(--danger-bg)",
                      border: "1px solid var(--danger)",
                      fontSize: "11.5px",
                      color: "var(--text-primary)",
                    }}
                  >
                    <strong>⛔ Mục bị chặn ({plan.blocked.length} — không thực thi):</strong>
                    {plan.blocked.slice(0, 3).map((b, i) => (
                      <div key={i} style={{ marginTop: "2px" }}>
                        [{b.code}] {b.path} — {b.reason}
                      </div>
                    ))}
                  </div>
                )}

                <div
                  style={{
                    maxHeight: "130px",
                    overflowY: "auto",
                    fontSize: "11px",
                    color: "var(--text-secondary)",
                    fontFamily: "monospace",
                    display: "flex",
                    flexDirection: "column",
                    gap: "3px",
                  }}
                >
                  {plan.items.slice(0, 12).map((it) => (
                    <div key={it.seq} style={{ whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                      • [{it.backend}] {it.path} ({formatBytes(it.size_bytes)})
                    </div>
                  ))}
                  {plan.items.length > 12 && (
                    <div style={{ color: "var(--text-muted)", fontStyle: "italic" }}>
                      ... và {plan.items.length - 12} mục khác
                    </div>
                  )}
                </div>
              </div>
            ))}
          </div>

          {/* Right: Impact Summary, Undo Guarantee & Confirmation */}
          <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
            <div
              style={{
                padding: "14px",
                backgroundColor: "var(--bg-app)",
                borderRadius: "8px",
                border: "1px solid var(--border-subtle)",
                display: "flex",
                flexDirection: "column",
                gap: "8px",
                fontSize: "12px",
              }}
            >
              <strong style={{ fontSize: "13px", color: "var(--text-primary)" }}>
                📊 Tác Động Dự Kiến
              </strong>
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <span style={{ color: "var(--text-secondary)" }}>Tổng mục hợp lệ:</span>
                <strong>{summary.totalFiles} tệp</strong>
              </div>
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <span style={{ color: "var(--text-secondary)" }}>Dung lượng ước tính:</span>
                <strong style={{ color: "var(--accent-primary)" }}>
                  {formatBytes(summary.totalEstimatedBytes)}
                </strong>
              </div>
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <span style={{ color: "var(--text-secondary)" }}>Cảnh báo / Bị chặn:</span>
                <strong>
                  {summary.totalWarnings} / {summary.totalBlocked}
                </strong>
              </div>
              <div style={{ fontSize: "11px", color: "var(--text-muted)", lineHeight: 1.45 }}>
                Lưu ý: Dung lượng ước tính đã loại trừ non-contained hardlinks. Dung lượng thực tế sẽ được ghi nhận sau khi hoàn tất.
              </div>
            </div>

            <div
              style={{
                padding: "12px 14px",
                backgroundColor: "var(--success-bg)",
                border: "1px solid var(--success)",
                borderRadius: "8px",
                fontSize: "12px",
                lineHeight: 1.5,
                color: "var(--text-primary)",
              }}
            >
              <strong>↩ Phương thức & Khả năng hoàn tác:</strong>
              <div style={{ marginTop: "4px" }}>
                Chế độ áp dụng: <strong>{summary.backends.join(", ") || "Vault"}</strong>.
              </div>
              <div style={{ marginTop: "4px", fontSize: "11.5px" }}>
                • <strong>Kho Cách Ly Vault</strong>: Hoàn tác được ở tab Lịch sử; khôi phục không ghi đè (tự gắn hậu tố <code>(khôi phục)</code>).
                <br />• <strong>Preconditions (E-QUA-011)</strong>: Tự động dừng nếu bản giữ lại trên ổ khác bị sửa hoặc xóa.
              </div>
            </div>

            <label
              style={{
                display: "flex",
                alignItems: "flex-start",
                gap: "8px",
                padding: "10px 12px",
                borderRadius: "8px",
                border: "1px solid var(--border-default)",
                backgroundColor: "var(--bg-app)",
                fontSize: "12px",
                cursor: "pointer",
                color: "var(--text-primary)",
              }}
            >
              <input
                type="checkbox"
                checked={confirmed}
                onChange={(e) => setConfirmed(e.target.checked)}
                disabled={executing || summary.isExpired}
                style={{ marginTop: "2px" }}
              />
              <span>
                Tôi đã kiểm tra danh sách mục, cảnh báo liên quan và hiểu phạm vi tác động dự kiến.
              </span>
            </label>
          </div>
        </div>

        {/* Footer */}
        <div
          style={{
            padding: "14px 20px",
            borderTop: "1px solid var(--border-subtle)",
            display: "flex",
            justifyContent: "flex-end",
            gap: "10px",
          }}
        >
          <button
            type="button"
            onClick={onCancel}
            disabled={executing}
            style={{
              padding: "8px 16px",
              fontSize: "13px",
              backgroundColor: "transparent",
              border: "1px solid var(--border-default)",
              borderRadius: "6px",
              color: "var(--text-primary)",
              cursor: executing ? "not-allowed" : "pointer",
            }}
          >
            Hủy Bỏ (Esc)
          </button>
          <button
            type="button"
            onClick={onConfirmExecute}
            disabled={executing || !confirmed || summary.isExpired}
            style={{
              padding: "8px 20px",
              fontSize: "13px",
              fontWeight: 700,
              backgroundColor: executing || !confirmed || summary.isExpired ? "var(--border-default)" : "#10b981",
              border: "none",
              borderRadius: "6px",
              color: "#fff",
              cursor: executing || !confirmed || summary.isExpired ? "not-allowed" : "pointer",
            }}
          >
            {executing ? "Đang Chuyển Vào Vault..." : "Xác Nhận & Đưa Vào Vault Từng Ổ"}
          </button>
        </div>
      </div>
    </div>
  );
}
