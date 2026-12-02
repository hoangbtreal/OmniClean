import { useState } from "react";
import { invoke } from "../tauri";

export function OrphanView() {
  const [scanning, setScanning] = useState(false);
  const [statusMsg, setStatusMsg] = useState(
    "Sử dụng tab Dọn Dự Án Lập Trình (S06) hoặc quét tệp dư thừa an toàn qua Kho Cách Ly S04."
  );

  const handleScan = async () => {
    setScanning(true);
    try {
      await invoke("orphan_scan", {});
      setStatusMsg("✅ Đã hoàn tất quét tệp dư thừa.");
    } catch (err) {
      setStatusMsg(`ℹ️ Trạng thái: ${err}`);
    } finally {
      setScanning(false);
    }
  };

  return (
    <div
      style={{
        backgroundColor: "var(--bg-surface)",
        border: "1px solid var(--border-subtle)",
        borderRadius: "10px",
        padding: "20px 24px",
        display: "flex",
        justifyContent: "space-between",
        alignItems: "center",
        gap: "12px",
      }}
    >
      <div>
        <h3 style={{ fontSize: "15px", fontWeight: 700, margin: 0 }}>🤖 Dọn Tệp Dư Thừa Cũ</h3>
        <p style={{ fontSize: "12.5px", color: "var(--text-secondary)", marginTop: "4px" }}>
          {statusMsg}
        </p>
      </div>
      <button
        onClick={() => void handleScan()}
        disabled={scanning}
        style={{
          padding: "8px 16px",
          fontSize: "13px",
          fontWeight: 600,
          borderRadius: "6px",
          border: "none",
          backgroundColor: "var(--accent-primary)",
          color: "#fff",
          cursor: scanning ? "not-allowed" : "pointer",
        }}
      >
        {scanning ? "⏳ Đang quét..." : "Quét Dư Thừa"}
      </button>
    </div>
  );
}
