import React from "react";

export interface DevArtifactItem {
  rel_path: string;
  bytes: number;
  files: number;
  confidence: "high" | "medium" | "low";
  restore_cmd: string;
  warnings: string[];
  level?: number;
  lock_strength?: string;
  has_release_artifacts?: boolean;
}

export interface DevProjectItem {
  id: number;
  root: string;
  ecosystem: string;
  last_activity: number;
  inactive_days: number;
  git_state: "clean" | "dirty" | "no_git" | "timeout";
  artifacts: DevArtifactItem[];
  total_bytes: number;
  total_files: number;
  marker_file: string;
}

export interface DevProgressItem {
  run_id: number;
  phase: string;
  projects_found: number;
  done: number;
  total: number;
}

interface VolumeOption {
  volume_key: string;
  label: string;
  has_complete_index?: boolean;
}

interface DevCleanViewProps {
  volumes: VolumeOption[];
  selectedVolume: string;
  onSelectVolume: (v: string) => void;
  inactiveDays: number;
  onChangeInactiveDays: (d: number) => void;
  includeActive: boolean;
  onToggleIncludeActive: (v: boolean) => void;
  scanning: boolean;
  executing: boolean;
  progress: DevProgressItem | null;
  projects: DevProjectItem[];
  selection: Record<string, boolean>;
  onToggleSelection: (key: string) => void;
  onSelectPreset: (mode: "level1" | "level2" | "none") => void;
  onScan: () => void;
  onCancel: () => void;
  onExecute: (purgeImmediately: boolean) => void;
}

function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export const DevCleanView: React.FC<DevCleanViewProps> = ({
  volumes,
  selectedVolume,
  onSelectVolume,
  inactiveDays,
  onChangeInactiveDays,
  includeActive,
  onToggleIncludeActive,
  scanning,
  executing,
  progress,
  projects,
  selection,
  onToggleSelection,
  onSelectPreset,
  onScan,
  onCancel,
  onExecute,
}) => {
  const selectedStats = React.useMemo(() => {
    let count = 0;
    let bytes = 0;
    projects.forEach((p) => {
      p.artifacts.forEach((a) => {
        if (selection[`${p.root}::${a.rel_path}`]) {
          count += 1;
          bytes += a.bytes;
        }
      });
    });
    return { count, bytes };
  }, [projects, selection]);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
      {/* Header & Controls */}
      <div
        style={{
          backgroundColor: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
          borderRadius: "12px",
          padding: "16px 20px",
          display: "flex",
          flexDirection: "column",
          gap: "12px",
        }}
      >
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "12px" }}>
          <div>
            <h3 style={{ margin: 0, fontSize: "16px", fontWeight: 800, color: "var(--text-primary)" }}>
              💻 Thu Gọn Dự Án (3 Stack: Rust · Node · Python)
            </h3>
            <p style={{ margin: "4px 0 0", fontSize: "12px", color: "var(--text-secondary)" }}>
              Phân tách 2 mức an toàn: Tỉa Nhẹ khi đang code & Đóng Băng theo Lockfile chuẩn khi hoàn tất.
            </p>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
            <select
              value={selectedVolume}
              onChange={(e) => onSelectVolume(e.target.value)}
              disabled={scanning}
              style={{
                padding: "7px 10px",
                borderRadius: "6px",
                border: "1px solid var(--border-subtle)",
                backgroundColor: "var(--bg-app)",
                color: "var(--text-primary)",
                fontSize: "12.5px",
              }}
            >
              {volumes.length === 0 ? (
                <option value={selectedVolume}>{selectedVolume}</option>
              ) : (
                volumes.map((v) => (
                  <option key={v.volume_key} value={v.volume_key}>
                    {v.volume_key} {v.label ? `(${v.label})` : ""}{" "}
                    {v.has_complete_index === false ? "— Chưa index" : ""}
                  </option>
                ))
              )}
            </select>

            <select
              value={inactiveDays}
              onChange={(e) => onChangeInactiveDays(Number(e.target.value))}
              disabled={scanning}
              style={{
                padding: "7px 10px",
                borderRadius: "6px",
                border: "1px solid var(--border-subtle)",
                backgroundColor: "var(--bg-app)",
                color: "var(--text-primary)",
                fontSize: "12.5px",
              }}
            >
              <option value={0}>Mọi dự án (0+ ngày)</option>
              <option value={14}>&ge; 14 ngày chưa sửa</option>
              <option value={30}>&ge; 30 ngày chưa sửa</option>
              <option value={90}>&ge; 90 ngày chưa sửa</option>
            </select>

            <label style={{ display: "flex", alignItems: "center", gap: "6px", fontSize: "12px", color: "var(--text-secondary)", cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={includeActive}
                onChange={(e) => onToggleIncludeActive(e.target.checked)}
                disabled={scanning}
              />
              Gồm dự án đang code
            </label>

            {scanning ? (
              <button
                onClick={onCancel}
                style={{
                  padding: "8px 14px",
                  borderRadius: "6px",
                  border: "none",
                  backgroundColor: "var(--danger)",
                  color: "#fff",
                  fontWeight: 700,
                  fontSize: "12.5px",
                  cursor: "pointer",
                }}
              >
                ⏹ Hủy Quét
              </button>
            ) : (
              <button
                onClick={onScan}
                style={{
                  padding: "8px 16px",
                  borderRadius: "6px",
                  border: "none",
                  backgroundColor: "var(--accent-primary)",
                  color: "#fff",
                  fontWeight: 700,
                  fontSize: "12.5px",
                  cursor: "pointer",
                }}
              >
                🔍 Quét Dự Án Ổ {selectedVolume}
              </button>
            )}
          </div>
        </div>

        {scanning && progress && (
          <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
            Đang quét ({progress.phase}): tìm thấy {progress.projects_found} dự án ({progress.done}/{progress.total})...
          </div>
        )}

        {/* 2-Level Advisory Cards */}
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))",
            gap: "10px",
          }}
        >
          <button
            onClick={() => onSelectPreset("level1")}
            disabled={projects.length === 0}
            style={{
              textAlign: "left",
              padding: "12px 14px",
              borderRadius: "8px",
              border: "1px solid var(--success)",
              backgroundColor: "var(--bg-app)",
              cursor: projects.length === 0 ? "not-allowed" : "pointer",
              display: "flex",
              flexDirection: "column",
              gap: "4px",
            }}
          >
            <span style={{ fontSize: "12.5px", fontWeight: 700, color: "var(--success)" }}>
              🟢 Chọn Mức 1: Tỉa Nhẹ (Đang Code)
            </span>
            <span style={{ fontSize: "11.5px", color: "var(--text-secondary)" }}>
              Chỉ chọn cache tự sinh (incremental, __pycache__, .next/cache). Giữ nguyên thư viện & bản release.
            </span>
          </button>

          <button
            onClick={() => onSelectPreset("level2")}
            disabled={projects.length === 0}
            style={{
              textAlign: "left",
              padding: "12px 14px",
              borderRadius: "8px",
              border: "1px solid var(--accent-primary)",
              backgroundColor: "var(--bg-app)",
              cursor: projects.length === 0 ? "not-allowed" : "pointer",
              display: "flex",
              flexDirection: "column",
              gap: "4px",
            }}
          >
            <span style={{ fontSize: "12.5px", fontWeight: 700, color: "var(--accent-primary)" }}>
              🔵 Chọn Mức 2: Đóng Băng (Code Xong)
            </span>
            <span style={{ fontSize: "11.5px", color: "var(--text-secondary)" }}>
              Chỉ tự chọn mục đạt Lockfile chuẩn, không chứa thành phẩm (.exe/.whl) và không có tệp bảo vệ G03.
            </span>
          </button>
        </div>
      </div>

      {/* Results List */}
      {projects.length === 0 ? (
        <div
          style={{
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            borderRadius: "12px",
            padding: "28px",
            textAlign: "center",
            color: "var(--text-muted)",
            fontSize: "13px",
          }}
        >
          {scanning
            ? "Đang phân tích các dự án lập trình..."
            : "Bấm [🔍 Quét Dự Án] để liệt kê các dự án Rust, Node.js, Python và lựa chọn mức thu gọn phù hợp."}
        </div>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
          {projects.map((proj) => (
            <div
              key={proj.root}
              style={{
                backgroundColor: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                borderRadius: "10px",
                padding: "14px 16px",
                display: "flex",
                flexDirection: "column",
                gap: "10px",
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "8px" }}>
                <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                  <span
                    style={{
                      fontSize: "11px",
                      fontWeight: 700,
                      padding: "2px 8px",
                      borderRadius: "4px",
                      backgroundColor: "var(--accent-primary)",
                      color: "#fff",
                      textTransform: "uppercase",
                    }}
                  >
                    {proj.ecosystem}
                  </span>
                  <strong style={{ fontSize: "13px", color: "var(--text-primary)", fontFamily: "monospace" }}>
                    {proj.root}
                  </strong>
                  <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                    ({proj.marker_file} · {proj.inactive_days} ngày chưa sửa · Git: {proj.git_state})
                  </span>
                </div>
                <strong style={{ fontSize: "13px", color: "var(--warning)" }}>
                  {formatSize(proj.total_bytes)}
                </strong>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                {proj.artifacts.map((art) => {
                  const key = `${proj.root}::${art.rel_path}`;
                  const isLockedG03 = art.warnings.some((w) => w.includes("G03"));
                  const lvl = art.level ?? 2;
                  const lockStr = art.lock_strength ?? "n/a";
                  return (
                    <label
                      key={key}
                      style={{
                        display: "flex",
                        flexDirection: "column",
                        gap: "4px",
                        padding: "9px 12px",
                        borderRadius: "8px",
                        backgroundColor: "var(--bg-app)",
                        border: "1px solid var(--border-subtle)",
                        cursor: isLockedG03 ? "not-allowed" : "pointer",
                        opacity: isLockedG03 ? 0.65 : 1,
                      }}
                    >
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                          <input
                            type="checkbox"
                            checked={!!selection[key]}
                            disabled={isLockedG03}
                            onChange={() => onToggleSelection(key)}
                          />
                          <span style={{ fontFamily: "monospace", fontSize: "12.5px", fontWeight: 700, color: "var(--text-primary)" }}>
                            {art.rel_path}
                          </span>
                          <span
                            style={{
                              fontSize: "10.5px",
                              fontWeight: 700,
                              padding: "1px 7px",
                              borderRadius: "999px",
                              border: `1px solid ${lvl === 1 ? "var(--success)" : "var(--accent-primary)"}`,
                              color: lvl === 1 ? "var(--success)" : "var(--accent-primary)",
                            }}
                          >
                            {lvl === 1 ? "Mức 1 · Tỉa nhẹ" : "Mức 2 · Đóng băng"}
                          </span>
                          {lvl === 2 && lockStr !== "n/a" && (
                            <span
                              style={{
                                fontSize: "10.5px",
                                fontWeight: 600,
                                padding: "1px 7px",
                                borderRadius: "999px",
                                backgroundColor: "var(--bg-surface)",
                                border: "1px solid var(--border-subtle)",
                                color: lockStr === "strong" ? "var(--success)" : "var(--warning)",
                              }}
                            >
                              {lockStr === "strong"
                                ? "🔒 Lockfile chuẩn"
                                : lockStr === "weak"
                                ? "⚠️ Lockfile yếu"
                                : "🔓 Không lockfile"}
                            </span>
                          )}
                          {art.has_release_artifacts && (
                            <span
                              style={{
                                fontSize: "10.5px",
                                fontWeight: 700,
                                padding: "1px 7px",
                                borderRadius: "999px",
                                backgroundColor: "var(--bg-surface)",
                                border: "1px solid var(--warning)",
                                color: "var(--warning)",
                              }}
                            >
                              📦 Có thành phẩm
                            </span>
                          )}
                        </div>
                        <span style={{ fontSize: "12px", fontWeight: 700, color: "var(--text-primary)" }}>
                          {formatSize(art.bytes)} ({art.files} tệp)
                        </span>
                      </div>

                      <div style={{ fontSize: "11px", color: "var(--text-muted)", paddingLeft: "22px" }}>
                        Khôi phục: <code>{art.restore_cmd}</code>
                      </div>

                      {art.warnings.length > 0 && (
                        <div style={{ fontSize: "11px", color: "var(--warning)", paddingLeft: "22px" }}>
                          {art.warnings.join(" · ")}
                        </div>
                      )}
                    </label>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Action Footer */}
      {projects.length > 0 && (
        <div
          style={{
            position: "sticky",
            bottom: 0,
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            borderRadius: "10px",
            padding: "12px 16px",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            flexWrap: "wrap",
            gap: "12px",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: "12px", fontSize: "12.5px" }}>
            <span>
              Đã chọn: <strong>{selectedStats.count}</strong> thư mục (
              <strong style={{ color: "var(--accent-primary)" }}>{formatSize(selectedStats.bytes)}</strong>)
            </span>
            <button
              onClick={() => onSelectPreset("none")}
              style={{
                background: "transparent",
                border: "none",
                color: "var(--text-secondary)",
                fontSize: "12px",
                cursor: "pointer",
                textDecoration: "underline",
              }}
            >
              Bỏ chọn tất cả
            </button>
          </div>

          <div style={{ display: "flex", gap: "10px" }}>
            <button
              onClick={() => onExecute(false)}
              disabled={executing || selectedStats.count === 0}
              style={{
                padding: "8px 14px",
                borderRadius: "6px",
                border: "1px solid var(--border-subtle)",
                backgroundColor: "var(--bg-surface-hover)",
                color: "var(--text-primary)",
                fontWeight: 700,
                fontSize: "12.5px",
                cursor: executing || selectedStats.count === 0 ? "not-allowed" : "pointer",
              }}
            >
              📦 Đưa Vào Kho Cách Ly (S04)
            </button>
            <button
              onClick={() => onExecute(true)}
              disabled={executing || selectedStats.count === 0}
              style={{
                padding: "8px 16px",
                borderRadius: "6px",
                border: "none",
                backgroundColor: "var(--accent-primary)",
                color: "#fff",
                fontWeight: 700,
                fontSize: "12.5px",
                cursor: executing || selectedStats.count === 0 ? "not-allowed" : "pointer",
              }}
            >
              {executing ? "⏳ Đang xử lý..." : "⚡ Giải Phóng Dung Lượng Ngay"}
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
