import React, { useRef, useEffect, useState, useMemo } from "react";
import { invoke } from "../../tauri";

export interface TreeNode {
  id?: number;
  name: string;
  path: string;
  size: number; // bytes
  files?: number;
  is_dir?: boolean;
  kind?: string | null;
  children?: TreeNode[];
}

interface RectNode {
  node: TreeNode;
  x: number;
  y: number;
  w: number;
  h: number;
  depth: number;
  color: string;
}

// Bảng màu phân tầng theo độ sâu chuẩn Fluent Dark
const DEPTH_COLORS = [
  "#1D72FE", // Blue
  "#06B6D4", // Cyan
  "#8B5CF6", // Purple
  "#10B981", // Emerald
  "#F59E0B", // Amber
  "#EC4899", // Pink
  "#6366F1", // Indigo
];

function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const k = 1024;
  const sizes = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return parseFloat((bytes / Math.pow(k, i)).toFixed(2)) + " " + sizes[i];
}

// Thuật toán Squarified Treemap (Tối ưu tỷ lệ khung hình gần hình vuông nhất)
function squarify(
  children: TreeNode[],
  x: number,
  y: number,
  w: number,
  h: number,
  depth: number
): RectNode[] {
  if (children.length === 0 || w <= 0 || h <= 0) return [];

  const totalValue = children.reduce((sum, c) => sum + (c.size || 1), 0);
  if (totalValue <= 0) return [];

  const rects: RectNode[] = [];
  let curX = x;
  let curY = y;
  let curW = w;
  let curH = h;

  // Sắp xếp các phần tử từ lớn nhất đến nhỏ nhất
  const sorted = [...children].sort((a, b) => b.size - a.size);

  let i = 0;
  while (i < sorted.length) {
    const isHorizontal = curW >= curH;
    const side = isHorizontal ? curH : curW;
    const otherSide = isHorizontal ? curW : curH;

    // Chọn số lượng phần tử cho một hàng sao cho tỷ lệ gần 1 nhất
    let row: TreeNode[] = [sorted[i]];
    let rowSum = sorted[i].size || 1;
    let j = i + 1;

    while (j < sorted.length) {
      const nextItem = sorted[j];
      const nextSum = rowSum + (nextItem.size || 1);
      
      const curWorst = worstAspect(row, rowSum, side, totalValue, otherSide);
      const nextWorst = worstAspect([...row, nextItem], nextSum, side, totalValue, otherSide);

      if (nextWorst <= curWorst) {
        row.push(nextItem);
        rowSum = nextSum;
        j++;
      } else {
        break;
      }
    }

    // Đặt vị trí cho các phần tử trong hàng
    const rowLength = (rowSum / totalValue) * otherSide;
    let offset = 0;

    for (const item of row) {
      const itemSpan = ((item.size || 1) / rowSum) * side;
      const rx = isHorizontal ? curX : curX + offset;
      const ry = isHorizontal ? curY + offset : curY;
      const rw = isHorizontal ? rowLength : itemSpan;
      const rh = isHorizontal ? itemSpan : rowLength;

      // Chọn màu phân tầng
      const colorIndex = (depth + rects.length) % DEPTH_COLORS.length;
      const color = DEPTH_COLORS[colorIndex];

      rects.push({
        node: item,
        x: rx,
        y: ry,
        w: rw,
        h: rh,
        depth,
        color,
      });

      offset += itemSpan;
    }

    // Cập nhật không gian còn lại
    if (isHorizontal) {
      curX += rowLength;
      curW -= rowLength;
    } else {
      curY += rowLength;
      curH -= rowLength;
    }

    i = j;
  }

  return rects;
}

function worstAspect(
  row: TreeNode[],
  sum: number,
  side: number,
  total: number,
  otherSide: number
): number {
  if (sum <= 0 || side <= 0) return Infinity;
  const rowLength = (sum / total) * otherSide;
  if (rowLength <= 0) return Infinity;

  let maxAspect = 0;
  for (const item of row) {
    const itemSpan = ((item.size || 1) / sum) * side;
    if (itemSpan <= 0) continue;
    const aspect = Math.max(rowLength / itemSpan, itemSpan / rowLength);
    if (aspect > maxAspect) maxAspect = aspect;
  }
  return maxAspect;
}

interface TreemapProps {
  data: TreeNode;
  onSelect?: (node: TreeNode) => void;
  onDrillDown?: (node: TreeNode) => Promise<TreeNode[] | null> | TreeNode[] | null;
}

function canDrillInto(node: TreeNode): boolean {
  if (node.children && node.children.length > 0) return true;
  return Boolean(node.is_dir && typeof node.id === "number" && node.id > 0);
}

export default function TreemapCanvas({ data, onSelect, onDrillDown }: TreemapProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const lastBenchDataRef = useRef<TreeNode | null>(null);
  const [dimensions, setDimensions] = useState({ width: 800, height: 450 });
  const [hoveredNode, setHoveredNode] = useState<{ rect: RectNode; mouseX: number; mouseY: number } | null>(null);
  const [contextMenu, setContextMenu] = useState<{ x: number; y: number; node: TreeNode } | null>(null);

  useEffect(() => {
    const handleGlobalClick = () => setContextMenu(null);
    window.addEventListener("click", handleGlobalClick);
    return () => window.removeEventListener("click", handleGlobalClick);
  }, []);

  // Lịch sử duyệt (Breadcrumb drill-down)
  const [history, setHistory] = useState<TreeNode[]>([data]);
  const drillingRef = useRef(false);
  const currentRoot = history[history.length - 1];

  useEffect(() => {
    setHistory([data]);
    setHoveredNode(null);
    setContextMenu(null);
  }, [data]);

  // Cập nhật kích thước canvas theo container
  useEffect(() => {
    if (!containerRef.current) return;
    const obs = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) {
        const { width, height } = entry.contentRect;
        if (width > 50 && height > 50) {
          setDimensions({ width: Math.floor(width), height: Math.floor(height) });
        }
      }
    });
    obs.observe(containerRef.current);
    return () => obs.disconnect();
  }, []);

  // Tính toán danh sách ô chữ nhật (RectNodes)
  const layoutRects = useMemo(() => {
    if (!currentRoot.children || currentRoot.children.length === 0) return [];
    return squarify(
      currentRoot.children,
      0,
      0,
      dimensions.width,
      dimensions.height,
      history.length
    );
  }, [currentRoot, dimensions, history.length]);

  // Vẽ Canvas
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, dimensions.width, dimensions.height);

    for (const r of layoutRects) {
      if (r.w < 2 || r.h < 2) continue; // Level of Detail (LOD)

      // Vẽ hình chữ nhật
      ctx.fillStyle = r.color + "22"; // 13% opacity background
      ctx.strokeStyle = r.color + "88";
      ctx.lineWidth = 1;

      ctx.beginPath();
      ctx.rect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1);
      ctx.fill();
      ctx.stroke();

      // Nếu ô đủ lớn, vẽ tên và kích thước
      if (r.w > 55 && r.h > 35) {
        ctx.fillStyle = "#F8FAFC";
        ctx.font = "600 11px Segoe UI, sans-serif";
        const text = r.node.name;
        ctx.fillText(text, r.x + 6, r.y + 16, r.w - 12);

        ctx.fillStyle = "#94A3B8";
        ctx.font = "400 10px Segoe UI, sans-serif";
        ctx.fillText(formatBytes(r.node.size), r.x + 6, r.y + 30, r.w - 12);
      }
    }

    // Vẽ highlight cho ô đang hover
    if (hoveredNode) {
      const { rect } = hoveredNode;
      ctx.strokeStyle = "#FFFFFF";
      ctx.lineWidth = 2;
      ctx.strokeRect(rect.x + 1, rect.y + 1, rect.w - 2, rect.h - 2);
    }
  }, [layoutRects, dimensions, hoveredNode]);

  // Ghi mốc treemap_ready (chi gui 1 lan moi khi data thay doi; backend chi ghi neu MYOFFICE_BENCH=1)
  useEffect(() => {
    if (lastBenchDataRef.current === data) return;
    lastBenchDataRef.current = data;
    const rafId = requestAnimationFrame(() => {
      void invoke("bench_mark", { event: "treemap_ready" }).catch(() => {});
    });
    return () => cancelAnimationFrame(rafId);
  }, [data]);

  // Xử lý Mouse Move
  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const b = canvas.getBoundingClientRect();
    const mx = e.clientX - b.left;
    const my = e.clientY - b.top;

    const hit = layoutRects.find(
      (r) => mx >= r.x && mx <= r.x + r.w && my >= r.y && my <= r.y + r.h
    );

    if (hit) {
      setHoveredNode({ rect: hit, mouseX: mx, mouseY: my });
    } else {
      setHoveredNode(null);
    }
  };

  const drillInto = async (node: TreeNode) => {
    if (drillingRef.current) return;
    if (node.children && node.children.length > 0) {
      setHistory((prev) => [...prev, node]);
      setHoveredNode(null);
      if (onSelect) onSelect(node);
      return;
    }
    if (onDrillDown && node.is_dir && typeof node.id === "number" && node.id > 0) {
      drillingRef.current = true;
      try {
        const children = await onDrillDown(node);
        if (children) {
          const nextNode: TreeNode = { ...node, children };
          setHistory((prev) => [...prev, nextNode]);
          setHoveredNode(null);
          if (onSelect) onSelect(nextNode);
        }
      } finally {
        drillingRef.current = false;
      }
    }
  };

  // Xử lý Click (Drill down)
  const handleClick = () => {
    if (hoveredNode && canDrillInto(hoveredNode.rect.node)) {
      void drillInto(hoveredNode.rect.node);
    }
  };

  // Xử lý Chuột phải (Context Menu)
  const handleContextMenu = (e: React.MouseEvent<HTMLCanvasElement>) => {
    e.preventDefault();
    const canvas = canvasRef.current;
    if (!canvas) return;
    const b = canvas.getBoundingClientRect();
    const mx = e.clientX - b.left;
    const my = e.clientY - b.top;

    const hit = layoutRects.find(
      (r) => mx >= r.x && mx <= r.x + r.w && my >= r.y && my <= r.y + r.h
    );

    if (hit) {
      setContextMenu({ x: e.clientX, y: e.clientY, node: hit.node });
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", width: "100%", height: "100%", gap: "8px" }}>
      {/* Breadcrumb Navigation */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "6px",
          padding: "6px 12px",
          backgroundColor: "var(--bg-surface)",
          borderRadius: "6px",
          border: "1px solid var(--border-subtle)",
          fontSize: "12px",
          overflowX: "auto",
        }}
      >
        <span style={{ color: "var(--text-muted)" }}>Đường dẫn:</span>
        {history.map((node, idx) => (
          <React.Fragment key={node.path + idx}>
            <button
              onClick={() => setHistory(history.slice(0, idx + 1))}
              style={{
                background: "none",
                border: "none",
                color: idx === history.length - 1 ? "var(--accent-primary)" : "var(--text-secondary)",
                fontWeight: idx === history.length - 1 ? 600 : 400,
                cursor: "pointer",
                padding: "2px 4px",
                borderRadius: "4px",
              }}
            >
              {node.name || "Gốc đĩa"}
            </button>
            {idx < history.length - 1 && <span style={{ color: "var(--text-muted)" }}>/</span>}
          </React.Fragment>
        ))}
        {history.length > 1 && (
          <button
            onClick={() => setHistory(history.slice(0, history.length - 1))}
            style={{
              marginLeft: "auto",
              padding: "2px 8px",
              fontSize: "11px",
              backgroundColor: "var(--bg-surface-active)",
              color: "var(--text-primary)",
              border: "1px solid var(--border-default)",
              borderRadius: "4px",
              cursor: "pointer",
            }}
          >
            ← Quay lại
          </button>
        )}
      </div>

      {/* Canvas Treemap Container */}
      <div
        ref={containerRef}
        style={{
          flex: 1,
          position: "relative",
          backgroundColor: "var(--bg-surface)",
          borderRadius: "8px",
          border: "1px solid var(--border-subtle)",
          overflow: "hidden",
        }}
      >
        <canvas
          ref={canvasRef}
          width={dimensions.width}
          height={dimensions.height}
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoveredNode(null)}
          onClick={handleClick}
          onContextMenu={handleContextMenu}
          style={{ display: "block", cursor: hoveredNode && canDrillInto(hoveredNode.rect.node) ? "pointer" : "default" }}
        />

        {/* Hover Tooltip Float */}
        {hoveredNode && !contextMenu && (
          <div
            style={{
              position: "absolute",
              left: Math.min(hoveredNode.mouseX + 12, dimensions.width - 220),
              top: Math.min(hoveredNode.mouseY + 12, dimensions.height - 80),
              backgroundColor: "rgba(15, 23, 42, 0.95)",
              border: "1px solid var(--border-default)",
              borderRadius: "6px",
              padding: "8px 12px",
              fontSize: "12px",
              pointerEvents: "none",
              boxShadow: "0 4px 16px rgba(0,0,0,0.5)",
              backdropFilter: "blur(8px)",
              zIndex: 20,
            }}
          >
            <div style={{ fontWeight: 600, color: "var(--text-primary)", marginBottom: "2px" }}>
              {hoveredNode.rect.node.name}
            </div>
            <div style={{ color: "var(--accent-primary)", fontWeight: 700 }}>
              {formatBytes(hoveredNode.rect.node.size)}
            </div>
            <div style={{ fontSize: "10px", color: "var(--text-muted)", marginTop: "2px" }}>
              {hoveredNode.rect.node.id === -1
                ? `Nhóm gộp ${hoveredNode.rect.node.files ?? 0} mục nhỏ hơn`
                : hoveredNode.rect.node.children?.length
                ? `Chứa ${hoveredNode.rect.node.children.length} mục con (Bấm để mở)`
                : hoveredNode.rect.node.is_dir
                ? `Thư mục (${hoveredNode.rect.node.files ?? 0} tệp · Bấm để mở)`
                : "Tệp tin đơn lẻ (Bấm chuột phải để thao tác)"}
            </div>
          </div>
        )}

        {/* Context Menu Chuột Phải */}
        {contextMenu && (
          <div
            style={{
              position: "fixed",
              left: Math.min(contextMenu.x, window.innerWidth - 240),
              top: Math.min(contextMenu.y, window.innerHeight - 180),
              backgroundColor: "rgba(24, 28, 38, 0.98)",
              border: "1px solid var(--border-default)",
              borderRadius: "8px",
              padding: "6px",
              boxShadow: "0 8px 24px rgba(0,0,0,0.6)",
              backdropFilter: "blur(12px)",
              zIndex: 100,
              minWidth: "200px",
              fontSize: "12px",
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div style={{ padding: "6px 10px", fontWeight: 700, color: "var(--text-muted)", fontSize: "11px", borderBottom: "1px solid var(--border-subtle)", marginBottom: "4px" }}>
              {contextMenu.node.name}
            </div>
            {contextMenu.node.path && (
              <>
                <button
                  onClick={async () => {
                    try {
                      await invoke("open_in_explorer", { path: contextMenu.node.path });
                    } catch (e) {
                      alert("Không thể mở Explorer: " + e);
                    }
                    setContextMenu(null);
                  }}
                  style={{
                    width: "100%",
                    padding: "8px 10px",
                    textAlign: "left",
                    background: "transparent",
                    border: "none",
                    borderRadius: "4px",
                    color: "var(--text-primary)",
                    cursor: "pointer",
                    display: "flex",
                    alignItems: "center",
                    gap: "8px",
                  }}
                  onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-surface-hover)")}
                  onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
                >
                  📂 Mở Trong File Explorer
                </button>
                <button
                  onClick={() => {
                    navigator.clipboard.writeText(contextMenu.node.path);
                    setContextMenu(null);
                  }}
                  style={{
                    width: "100%",
                    padding: "8px 10px",
                    textAlign: "left",
                    background: "transparent",
                    border: "none",
                    borderRadius: "4px",
                    color: "var(--text-primary)",
                    cursor: "pointer",
                    display: "flex",
                    alignItems: "center",
                    gap: "8px",
                  }}
                  onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-surface-hover)")}
                  onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
                >
                  📋 Sao Chép Đường Dẫn
                </button>
              </>
            )}
            {canDrillInto(contextMenu.node) && (
              <button
                onClick={() => {
                  void drillInto(contextMenu.node);
                  setContextMenu(null);
                }}
                style={{
                  width: "100%",
                  padding: "8px 10px",
                  textAlign: "left",
                  background: "transparent",
                  border: "none",
                  borderRadius: "4px",
                  color: "var(--accent-primary)",
                  cursor: "pointer",
                  display: "flex",
                  alignItems: "center",
                  gap: "8px",
                }}
                onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "var(--bg-surface-hover)")}
                onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
              >
                🔍 Thu Phóng Vào Thư Mục
              </button>
            )}
            {contextMenu.node.path && (
              <button
                onClick={async () => {
                  if (window.confirm(`Bạn có chắc chắn muốn chuyển mục này vào Thùng rác an toàn?\n${contextMenu.node.path}`)) {
                    try {
                      await invoke("delete_path_to_trash", { path: contextMenu.node.path });
                      alert("Đã chuyển vào Thùng rác thành công!");
                    } catch (e) {
                      alert("Lỗi: " + e);
                    }
                  }
                  setContextMenu(null);
                }}
                style={{
                  width: "100%",
                  padding: "8px 10px",
                  textAlign: "left",
                  background: "transparent",
                  border: "none",
                  borderRadius: "4px",
                  color: "var(--danger)",
                  cursor: "pointer",
                  display: "flex",
                  alignItems: "center",
                  gap: "8px",
                  borderTop: "1px solid var(--border-subtle)",
                  marginTop: "4px",
                }}
                onMouseEnter={(e) => (e.currentTarget.style.backgroundColor = "rgba(239, 68, 68, 0.1)")}
                onMouseLeave={(e) => (e.currentTarget.style.backgroundColor = "transparent")}
              >
                🗑️ Chuyển Vào Thùng Rác (Recycle Bin)
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
