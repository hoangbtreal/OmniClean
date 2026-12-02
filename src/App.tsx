import { useState, useEffect, useCallback } from "react";
import { invoke, listen, isTauri, UnlistenFn } from "./tauri";
import TreemapCanvas, { TreeNode } from "./components/treemap/TreemapCanvas";
import { DashboardView } from "./components/DashboardView";
import { OrphanView } from "./components/OrphanView";
import { DevCleanView } from "./components/DevCleanView";
import { CleanupPlanModal } from "./components/CleanupPlanModal";
import { useI18n } from "./i18n";
import "./styles/fluent.css";

interface DriveInfo {
  free_mb: number;
  total_mb: number;
}

interface LicenseInfo {
  is_pro: boolean;
  license_type: string;
  status: string;
  machine_id: string;
  expires_at: string | null;
  days_remaining: number | null;
  customer_name: string | null;
  customer_email?: string | null;
  tier?: string;
  features?: string[];
  campaign_id?: string | null;
}

interface CleanCandidate {
  id: string;
  name: string;
  description: string;
  category: string;
  path: string;
  size_bytes: number;
  items_count: number;
  safety_score: number;
  risk_level: string;
  is_app_cache: boolean;
}

interface CleanExecutionReport {
  session_id: string;
  total_freed_bytes: number;
  cleaned_count: usize;
  errors: string[];
}

interface LeftoverAppFolder {
  id: string;
  app_name: string;
  path: string;
  size_bytes: number;
  category: string;
  confidence_score: number;
  safety_level: string;
  safety_score: number;
  reason: string;
  recommendation: string;
}

interface CleanupRecord {
  id: number;
  session_id: string;
  timestamp: string;
  total_freed_bytes: number;
  items_count: number;
  category: string;
  details_json: string;
}

interface SnapshotRecord {
  id: number;
  drive_letter: string;
  total_bytes: number;
  used_bytes: number;
  free_bytes: number;
  created_at: string;
}

interface DevArtifactDto {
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

interface DevProjectDto {
  id: number;
  root: string;
  ecosystem: string;
  last_activity: number;
  inactive_days: number;
  git_state: "clean" | "dirty" | "no_git" | "timeout";
  artifacts: DevArtifactDto[];
  total_bytes: number;
  total_files: number;
  marker_file: string;
}

interface DevProgressDto {
  run_id: number;
  phase: string;
  projects_found: number;
  done: number;
  total: number;
}

interface DevSelectionDto {
  project_root: string;
  rel_paths: string[];
}

interface WslDistroDto {
  id: string;
  name: string;
  version: number;
  vhdx_path: string;
  vhdx_bytes: number;
  sparse: boolean;
  is_docker: boolean;
  can_compact: boolean;
  blocked_reason?: string;
}

interface WslUsageDto {
  used_bytes: number;
  total_bytes: number;
}

interface WslPlanDto {
  plan_id: string;
  plan_hash: string;
  expires_at: number;
  distro_id: string;
  distro_name: string;
  vhdx_path: string;
  vhdx_bytes: number;
  used_bytes?: number;
  estimate_reclaim?: number;
  steps: string[];
  warnings: string[];
  blocked: string[];
}

interface WslProgressDto {
  phase: string;
  message: string;
}

interface WslResultDto {
  distro_name: string;
  size_before: number;
  size_after: number;
  reclaimed_bytes: number;
  free_bytes_after: number;
  duration_ms: number;
}

const formatSize = (bytes: number): string => {
  if (!bytes || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1_048_576) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1_073_741_824) return `${(bytes / 1_048_576).toFixed(1)} MB`;
  if (bytes < 1_099_511_627_776) return `${(bytes / 1_073_741_824).toFixed(2)} GB`;
  return `${(bytes / 1_099_511_627_776).toFixed(2)} TB`;
};

const formatDurationHms = (ms: number): string => {
  const totalSecs = Math.max(0, Math.floor(ms / 1000));
  const hrs = Math.floor(totalSecs / 3600);
  const mins = Math.floor((totalSecs % 3600) / 60);
  const secs = totalSecs % 60;
  return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
};

const formatDurationSecondsHms = (secsInput: number): string => {
  return formatDurationHms(secsInput * 1000);
};

const getDistroBranding = (name: string, is_docker: boolean) => {
  const lower = name.toLowerCase();
  if (is_docker || lower.includes("docker")) {
    return {
      icon: "🐳",
      color: "#38bdf8",
      bgColor: "rgba(56, 189, 248, 0.12)",
      borderColor: "rgba(56, 189, 248, 0.35)",
      badge: "Docker Desktop Managed",
      tagColor: "#38bdf8",
      desc: "Quản lý bởi Docker Desktop",
    };
  }
  if (lower.includes("ubuntu")) {
    return {
      icon: "🟠",
      color: "#f97316",
      bgColor: "rgba(249, 115, 22, 0.12)",
      borderColor: "rgba(249, 115, 22, 0.35)",
      badge: "Ubuntu Linux",
      tagColor: "#f97316",
      desc: "Bản phân phối Canonical Ubuntu",
    };
  }
  if (lower.includes("debian")) {
    return {
      icon: "🔴",
      color: "#e11d48",
      bgColor: "rgba(225, 29, 72, 0.12)",
      borderColor: "rgba(225, 29, 72, 0.35)",
      badge: "Debian GNU/Linux",
      tagColor: "#e11d48",
      desc: "Bản phân phối Debian Linux",
    };
  }
  if (lower.includes("kali")) {
    return {
      icon: "🐉",
      color: "#60a5fa",
      bgColor: "rgba(96, 165, 250, 0.12)",
      borderColor: "rgba(96, 165, 250, 0.35)",
      badge: "Kali Linux",
      tagColor: "#60a5fa",
      desc: "Bản phân phối Kali Security",
    };
  }
  if (lower.includes("arch")) {
    return {
      icon: "🏹",
      color: "#38bdf8",
      bgColor: "rgba(56, 189, 248, 0.12)",
      borderColor: "rgba(56, 189, 248, 0.35)",
      badge: "Arch Linux",
      tagColor: "#38bdf8",
      desc: "Bản phân phối Arch Rolling",
    };
  }
  return {
    icon: "🐧",
    color: "#10b981",
    bgColor: "rgba(16, 185, 129, 0.12)",
    borderColor: "rgba(16, 185, 129, 0.35)",
    badge: "WSL2 Linux",
    tagColor: "#10b981",
    desc: "Bản phân phối Linux WSL2",
  };
};

export type StartupScope = 'hkcu_run' | 'hklm_run' | 'hklm_run32' | 'folder_user' | 'folder_common';
export type Recommendation = 'safe' | 'tradeoff' | 'keep' | 'unknown';
export type ItemState = 'enabled' | 'disabled' | 'unknown';

export interface StartupItemDto {
  id: string;
  name: string;
  command: string;
  scope: StartupScope;
  scope_display: string;
  state: ItemState;
  can_toggle: boolean;
  recommendation: Recommendation;
  reason: string;
  publisher?: string | null;
  file_exists: boolean;
  target_path?: string | null;
}

export interface StartupChangeDto {
  change_id: string;
  item_id: string;
  item_name: string;
  timestamp: string;
  action: string;
  old_bytes: number[];
  new_bytes: number[];
  reverted: boolean;
}

export interface ServiceItemDto {
  service_name: string;
  display_name: string;
  status: string;
  start_type: string;
  binary_path?: string | null;
  is_microsoft: boolean;
}

export interface TaskItemDto {
  task_name: string;
  task_path: string;
  enabled: boolean;
  triggers: string[];
  actions: string[];
}

type usize = number;

interface DupxFolderCopy {
  seq: number;
  volume_key: string;
  path: string;
  file_count: number;
  total_bytes: number;
  keep: boolean;
}

interface DupxFolderGroup {
  folder_group_id: number;
  folder_name: string;
  total_bytes: number;
  file_count: number;
  reclaimable_bytes: number;
  copies: DupxFolderCopy[];
}

interface InstalledAppDto {
  id: string;
  scope: string;
  scope_label: string;
  key_name: string;
  name: string;
  version: string;
  publisher: string;
  install_date: string;
  install_location: string;
  real_size?: number | null;
  estimated_size?: number | null;
  kind: "msi" | "exe";
  class: "hidden" | "blocked" | "warn" | "normal";
  warnings: string[];
  blocked_reason?: string | null;
  is_running: boolean;
}

interface UninstallPlanDto {
  plan_id: string;
  plan_hash: string;
  expires_at: number;
  app_id: string;
  app_name: string;
  app_version: string;
  app_publisher: string;
  install_location: string;
  exe: string;
  args: string;
  full_command: string;
  silent: boolean;
  warnings: string[];
  blocked_reason?: string | null;
}

interface LeftoverCandidateDto {
  path: string;
  root: string;
  confidence: "high" | "medium";
  bytes: number;
  files: number;
  may_contain_user_data: boolean;
  default_selected: boolean;
}

interface LeftoversDto {
  app_id: string;
  app_name: string;
  candidates: LeftoverCandidateDto[];
  registry_remaining: string[];
}

interface IndexStatusDto {
  scan_state: string;
  last_sync: number;
  files: number;
  dirs: number;
  bytes: number;
}

interface TreemapNodeDto {
  id: number;
  name: string;
  size: number;
  files: number;
  is_dir: boolean;
  kind: string | null;
}

interface IndexProgressEvent {
  volume: string;
  files: number;
  dirs: number;
  bytes: number;
  elapsed_ms: number;
}

interface IndexDoneEvent {
  volume: string;
  files: number;
  dirs: number;
  bytes: number;
  errors: number;
  elapsed_ms: number;
}

interface BatchInfoDto {
  batch_id: string;
  created_at: number;
  kind: string;
  volume_key: string;
  vault_path?: string;
  state: string;
  totals: {
    items: number;
    files: number;
    dirs: number;
    bytes_moved: number;
    bytes_reclaimable_on_purge: number;
  };
  acl_hardened: boolean;
}

interface VaultItemDto {
  seq: number;
  original_path: string;
  is_dir: boolean;
  size_bytes: number;
  file_count: number;
  status: string;
}

interface IndexErrorEvent {
  volume: string;
  code: string;
  message: string;
}

interface FastScanAvailabilityDto {
  available: boolean;
  reason: string | null;
  helper_state: string;
}

interface IndexRefreshDto {
  mode: string;
  applied: number;
  duration_ms: number;
}

interface IndexRefreshedEvent {
  volume: string;
  mode: string;
  applied: number;
  duration_ms: number;
}

interface PlanItemDto {
  seq: number;
  path: string;
  is_dir: boolean;
  backend: string;
  size_bytes: number;
  file_count: number;
}

interface PlanTotalsDto {
  items: number;
  files: number;
  dirs: number;
  bytes_moved: number;
  bytes_reclaimable_on_purge: number;
}

interface PlanWarningDto {
  level: string;
  path: string;
  message: string;
  code: string;
}

interface PlanBlockedDto {
  path: string;
  reason: string;
  code: string;
}

interface PlanDto {
  plan_id: string;
  plan_hash: string;
  expires_at: number;
  kind: string;
  volume_key: string;
  items: PlanItemDto[];
  totals: PlanTotalsDto;
  warnings: PlanWarningDto[];
  blocked: PlanBlockedDto[];
}

interface BatchSummaryDto {
  batch_id: string;
  state: string;
  items_moved: number;
  items_failed: number;
  items_unverified: number;
  bytes_moved: number;
}

interface DupRunSummaryDto {
  run_id: number;
  volume_key: string;
  state: string;
  groups_count: number;
  duplicate_files_count: number;
  reclaimable_bytes: number;
  duration_ms: number;
}

interface DupProgressDto {
  run_id: number;
  phase: string;
  files_done: number;
  files_total: number;
  bytes_done: number;
  bytes_total: number;
  elapsed_ms: number;
}

interface DupEstimateDto {
  run_id: number;
  groups: number;
  bytes_to_read: number;
  eta_secs: number;
}

interface DupGroupDto {
  group_id: number;
  size: number;
  blake3_hex: string;
  members_count: number;
  reclaimable_bytes: number;
}

interface DupMemberDto {
  seq: number;
  path: string;
  mtime: number;
  keep: boolean;
  is_hardlink_primary: boolean;
  link_count: number;
}

// S05b Cross-Volume Deduplication Interfaces
interface VolumeInfo {
  volume_key: string;
  root_path: string;
  label: string;
  file_system: string;
  serial: string;
  drive_kind: "fixed" | "removable" | "remote" | "cdrom" | "ramdisk" | "unknown";
  has_complete_index: boolean;
  total_bytes: number;
  free_bytes: number;
}

interface DupxProgressDto {
  run_id: number;
  volume: string;
  phase: string;
  files_done: number;
  files_total: number;
  bytes_done: number;
  bytes_total: number;
  elapsed_ms: number;
}

interface DupxRunSummaryDto {
  run_id: number;
  volumes_scanned: string[];
  groups_found: number;
  members_found: number;
  reclaimable_bytes: number;
  bytes_hashed: number;
  needs_choice_groups: number;
  state: string;
}

interface DupxGroupDto {
  group_id: number;
  size: number;
  full_blake3_hex: string;
  members_count: number;
  volumes_count: number;
  reclaimable_bytes: number;
  needs_choice: boolean;
}

interface DupxMemberDto {
  group_id: number;
  seq: number;
  volume_key: string;
  path: string;
  size: number;
  created_at: number;
  modified_at: number;
  flags: number;
  keep: boolean;
}

function joinWindowsChildPath(parentPath: string, name: string, id: number): string {
  if (id < 0) return "";
  if (!parentPath) return name;
  return parentPath.endsWith("\\") ? `${parentPath}${name}` : `${parentPath}\\${name}`;
}

function mapTreemapNodes(parentPath: string, nodes: TreemapNodeDto[]): TreeNode[] {
  return nodes.map((n) => ({
    id: n.id,
    name: n.name,
    path: joinWindowsChildPath(parentPath, n.name, n.id),
    size: n.size,
    files: n.files,
    is_dir: n.is_dir,
    kind: n.kind,
  }));
}

export default function App() {
  const { lang, setLanguage, t } = useI18n();

  // Color Theme: light (Oceanic Azure mặc định), midnight (Tranquil Lily), dark (tối)
  const [theme, setTheme] = useState<"dark" | "light" | "midnight">(() => {
    return (localStorage.getItem("omniclean_theme_v2") as any) || "light";
  });

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("omniclean_theme_v2", theme);
  }, [theme]);

  // Sidebar active page (Omniclean Core)
  const [activeCleanerPage, setActiveCleanerPage] = useState<
    "dashboard" | "smart_clean" | "disk_tree" | "dev_clean" | "duplicates" | "apps" | "wsl" | "startup" | "timeline" | "history" | "settings" | "orphan"
  >("dashboard");

  // State hệ thống & Bản quyền Ed25519
  const [drive, setDrive] = useState<DriveInfo | null>(null);
  const [license, setLicense] = useState<LicenseInfo | null>(null);
  const [showLicenseModal, setShowLicenseModal] = useState(false);
  const [licenseInput, setLicenseInput] = useState("");
  const [authEmail, setAuthEmail] = useState("");
  const [authOtp, setAuthOtp] = useState("");
  const [promoCode, setPromoCode] = useState("");
  const [otpRequested, setOtpRequested] = useState(false);
  const [feedbackEmail, setFeedbackEmail] = useState("");
  const [feedbackMsg, setFeedbackMsg] = useState("");
  const [loading, setLoading] = useState(false);
  const [toastMsg, setToastMsg] = useState<string>("");

  // State OmniCleaner
  const [smartCandidates, setSmartCandidates] = useState<CleanCandidate[]>([]);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [treeData, setTreeData] = useState<TreeNode | null>(null);
  const [treeVolume, setTreeVolume] = useState<string>("C:");
  const [indexEnabled, setIndexEnabled] = useState<boolean>(true);
  const [indexStatus, setIndexStatus] = useState<IndexStatusDto | null>(null);
  const [indexProgress, setIndexProgress] = useState<IndexProgressEvent | null>(null);
  const [indexScanning, setIndexScanning] = useState<boolean>(false);
  const [helperState, setHelperState] = useState<string>("off");
  const [leftovers, setLeftovers] = useState<LeftoverAppFolder[]>([]);
  const [selectedLeftoverIds, setSelectedLeftoverIds] = useState<Set<string>>(new Set());
  const [auditHistory, setAuditHistory] = useState<CleanupRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotRecord[]>([]);
  const [vaultBatches, setVaultBatches] = useState<BatchInfoDto[]>([]);
  const [selectedVaultBatchIds, setSelectedVaultBatchIds] = useState<Set<string>>(new Set());
  const [expandedVaultBatchId, setExpandedVaultBatchId] = useState<string | null>(null);
  const [vaultBatchItems, setVaultBatchItems] = useState<Record<string, VaultItemDto[]>>({});
  const [loadingVaultItems, setLoadingVaultItems] = useState(false);
  const [confirmPurgeBatchIds, setConfirmPurgeBatchIds] = useState<string[] | null>(null);
  const [historyTab, setHistoryTab] = useState<"vault" | "receipts" | "timeline">("vault");

  // State Tệp Trùng Lặp (S05)
  const [dupScanning, setDupScanning] = useState(false);
  const [dupRunId, setDupRunId] = useState<number | null>(null);
  const [dupProgress, setDupProgress] = useState<DupProgressDto | null>(null);
  const [dupEstimate, setDupEstimate] = useState<DupEstimateDto | null>(null);
  const [dupSummary, setDupSummary] = useState<DupRunSummaryDto | null>(null);
  const [dupGroups, setDupGroups] = useState<DupGroupDto[]>([]);
  const [dupPage, setDupPage] = useState(0);
  const [selectedGroupId, setSelectedGroupId] = useState<number | null>(null);
  const [groupMembers, setGroupMembers] = useState<DupMemberDto[]>([]);
  const [loadingMembers, setLoadingMembers] = useState(false);
  const [dupPlan, setDupPlan] = useState<PlanDto | null>(null);
  const [executingPlan, setExecutingPlan] = useState(false);

  // State Tệp Trùng Lặp Xuyên Ổ (S05b Cross-Volume V2)
  const [dedupeCrossV2, setDedupeCrossV2] = useState<boolean>(true); // S05b-AC-12: Cờ V2 bật mặc định
  const [dupxVolumes, setDupxVolumes] = useState<VolumeInfo[]>([]);
  const [selectedVolumes, setSelectedVolumes] = useState<string[]>(["C:"]);
  const [preferVolume, setPreferVolume] = useState<string>("");
  const [includeRemovable, setIncludeRemovable] = useState(false);
  const [dupxScanning, setDupxScanning] = useState(false);
  const [dupxRunId, setDupxRunId] = useState<number | null>(null);
  const [dupxProgress, setDupxProgress] = useState<DupxProgressDto | null>(null);
  const [dupxSummary, setDupxSummary] = useState<DupxRunSummaryDto | null>(null);
  const [dupxGroups, setDupxGroups] = useState<DupxGroupDto[]>([]);
  const [dupxPage, setDupxPage] = useState(0);
  const [dupxSort, setDupxSort] = useState<"reclaimable_desc" | "size_desc" | "members_desc">("reclaimable_desc");
  const [selectedDupxGroupId, setSelectedDupxGroupId] = useState<number | null>(null);
  const [dupxGroupMembers, setDupxGroupMembers] = useState<DupxMemberDto[]>([]);
  const [loadingDupxMembers, setLoadingDupxMembers] = useState(false);
  const [dupxPlans, setDupxPlans] = useState<PlanDto[] | null>(null);
  const [makingDupxPlans, setMakingDupxPlans] = useState(false);
  const [executingDupxPlans, setExecutingDupxPlans] = useState(false);
  const [indexingVolume, setIndexingVolume] = useState<string | null>(null);
  const [dupxViewMode, setDupxViewMode] = useState<"folders" | "files">("folders");
  const [dupxFolders, setDupxFolders] = useState<DupxFolderGroup[]>([]);
  const [loadingDupxFolders, setLoadingDupxFolders] = useState(false);
  const [selectedFolderGroupId, setSelectedFolderGroupId] = useState<number | null>(null);
  const [selectedFolderGroupIds, setSelectedFolderGroupIds] = useState<Set<number>>(new Set());
  const [selectedDupxFileGroupIds, setSelectedDupxFileGroupIds] = useState<Set<number>>(new Set());
  const [pendingDeletedFolderPaths, setPendingDeletedFolderPaths] = useState<string[]>([]);
  const [pathContextMenu, setPathContextMenu] = useState<{
    x: number;
    y: number;
    path: string;
    kind: "file" | "folder";
  } | null>(null);

  useEffect(() => {
    if (!pathContextMenu) return;
    const closeMenu = () => setPathContextMenu(null);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPathContextMenu(null);
    };
    window.addEventListener("click", closeMenu);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("click", closeMenu);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [pathContextMenu]);

  const assessPathRisk = (
    targetPath: string,
    isDir: boolean
  ): {
    level: "danger" | "dev" | "caution" | "safe";
    badge: string;
    color: string;
    bg: string;
    advice: string;
  } => {
    const p = targetPath.toLowerCase().replace(/\//g, "\\");
    const lastDot = p.lastIndexOf(".");
    const ext = !isDir && lastDot > p.lastIndexOf("\\") ? p.slice(lastDot) : "";
    const inDownloadsOrTemp =
      p.includes("\\downloads\\") || p.includes("\\temp\\") || p.includes("\\tmp\\");

    if (p.includes("\\.git\\") || p.endsWith("\\.git")) {
      return {
        level: "danger",
        badge: "🔴 Không nên xóa",
        color: "#ef4444",
        bg: "rgba(239, 68, 68, 0.14)",
        advice: "Dữ liệu lịch sử Git của dự án. Xóa có thể làm hỏng kho mã nguồn — nên giữ nguyên.",
      };
    }

    if (
      p.includes("\\windows\\") ||
      p.includes("\\program files\\") ||
      p.includes("\\program files (x86)\\") ||
      p.includes("\\$myoffice.quarantine\\") ||
      p.includes("\\system volume information\\") ||
      (!inDownloadsOrTemp &&
        [".dll", ".sys", ".ocx", ".drv", ".mui", ".cpl", ".msc"].includes(ext))
    ) {
      return {
        level: "danger",
        badge: "🔴 Không nên xóa",
        color: "#ef4444",
        bg: "rgba(239, 68, 68, 0.14)",
        advice:
          "Thành phần chạy của phần mềm / hệ thống. Xóa lẻ có thể làm ứng dụng lỗi — nên giữ nguyên hoặc dùng tab Gỡ Cài Đặt Sâu.",
      };
    }

    if (
      p.includes("\\target\\debug\\") ||
      p.includes("\\target\\release\\") ||
      p.includes("\\target\\") ||
      p.includes("\\node_modules\\") ||
      p.includes("\\.venv\\") ||
      p.includes("\\__pycache__\\") ||
      p.includes("\\.gradle\\") ||
      p.includes("\\.next\\") ||
      p.includes("\\dist\\") ||
      p.includes("\\obj\\")
    ) {
      return {
        level: "dev",
        badge: "🟡 Dọn ở tab Dự Án",
        color: "#eab308",
        bg: "rgba(234, 179, 8, 0.14)",
        advice:
          "Tệp biên dịch trung gian của dự án lập trình (tự sinh lại khi build). Không nên xóa lẻ ở đây — hãy dùng tab Dọn Dự Án Lập Trình (S06).",
      };
    }

    if (
      p.includes("\\cache\\") ||
      p.includes("\\code cache\\") ||
      p.includes("\\gpucache\\") ||
      p.includes("\\cachestorage\\")
    ) {
      return {
        level: "dev",
        badge: "🟡 Dọn ở tab Chuyên Biệt",
        color: "#eab308",
        bg: "rgba(234, 179, 8, 0.14)",
        advice:
          "Bộ nhớ đệm trình duyệt / ứng dụng. Nên dùng Smart Clean hoặc dọn chuyên biệt thay vì xóa lẻ.",
      };
    }

    if (p.includes("\\appdata\\") || p.includes("\\programdata\\")) {
      return {
        level: "caution",
        badge: "🟠 Cân nhắc (Cấu hình)",
        color: "#f97316",
        bg: "rgba(249, 115, 22, 0.14)",
        advice:
          "Nằm trong AppData/ProgramData — có thể chứa cấu hình hoặc dữ liệu cục bộ của phần mềm. Kiểm tra kỹ trước khi xóa.",
      };
    }

    if (
      p.includes("\\onedrive\\") ||
      p.includes("\\google drive\\") ||
      p.includes("\\dropbox\\") ||
      p.includes("\\icloud\\")
    ) {
      return {
        level: "caution",
        badge: "🟠 Cân nhắc (Cloud)",
        color: "#f97316",
        bg: "rgba(249, 115, 22, 0.14)",
        advice:
          "Nằm trong thư mục đồng bộ đám mây — xóa có thể ảnh hưởng bản sao trên Cloud / thiết bị khác.",
      };
    }

    if ([".db", ".sqlite", ".sqlite3", ".pst", ".ost", ".accdb", ".kdbx", ".env", ".key", ".pem"].includes(ext)) {
      return {
        level: "caution",
        badge: "🟠 Cân nhắc (Dữ liệu)",
        color: "#f97316",
        bg: "rgba(249, 115, 22, 0.14)",
        advice:
          "Tệp cơ sở dữ liệu hoặc khóa bảo mật quan trọng — kiểm tra kỹ bản giữ lại trước khi chuyển vào Kho Cách Ly.",
      };
    }

    if (
      inDownloadsOrTemp ||
      p.includes("copy") ||
      p.includes("sao chép") ||
      /\(\d+\)/.test(p) ||
      [".zip", ".rar", ".7z", ".iso", ".msi"].includes(ext)
    ) {
      return {
        level: "safe",
        badge: "🟢 Nên dọn (An toàn)",
        color: "#10b981",
        bg: "rgba(16, 185, 129, 0.14)",
        advice: "Bản sao hoặc bộ cài tải trùng lặp — an toàn để chuyển vào Kho Cách Ly (có thể hoàn tác).",
      };
    }

    return {
      level: "safe",
      badge: "🟢 Bản sao thừa",
      color: "#10b981",
      bg: "rgba(16, 185, 129, 0.12)",
      advice: "Bản sao trùng khớp từng byte (BLAKE3). Kiểm tra bản giữ lại phù hợp rồi chuyển vào Kho Cách Ly.",
    };
  };

  const openPathContextMenu = (
    e: React.MouseEvent,
    targetPath: string,
    kind: "file" | "folder"
  ) => {
    e.preventDefault();
    e.stopPropagation();
    const maxW = typeof window !== "undefined" ? window.innerWidth - 260 : e.clientX;
    const maxH = typeof window !== "undefined" ? window.innerHeight - 120 : e.clientY;
    setPathContextMenu({
      x: Math.max(8, Math.min(e.clientX, maxW)),
      y: Math.max(8, Math.min(e.clientY, maxH)),
      path: targetPath,
      kind,
    });
  };

  const copyPathToClipboard = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setToastMsg(`📋 Đã sao chép đường dẫn: ${text}`);
    } catch {
      setToastMsg(`⚠️ Không thể sao chép vào clipboard: ${text}`);
    } finally {
      setPathContextMenu(null);
    }
  };

  // State S11 Deep Uninstaller (uninstall_v2)
  const [uninstallV2, setUninstallV2] = useState<boolean>(true);
  const [installedApps, setInstalledApps] = useState<InstalledAppDto[]>([]);
  const [loadingApps, setLoadingApps] = useState(false);
  const [includeHiddenApps, setIncludeHiddenApps] = useState(false);
  const [appSearchQuery, setAppSearchQuery] = useState("");
  const [appSort, setAppSort] = useState<"name" | "size">("size");
  const [activeUninstallPlan, setActiveUninstallPlan] = useState<UninstallPlanDto | null>(null);
  const [uninstallRunningState, setUninstallRunningState] = useState<string | null>(null);
  const [lastNotCompletedAppId, setLastNotCompletedAppId] = useState<string | null>(null);
  const [s11Leftovers, setS11Leftovers] = useState<LeftoversDto | null>(null);
  const [selectedS11Leftovers, setSelectedS11Leftovers] = useState<Set<string>>(new Set());

  const fmtSize = (bytes: number): string => {
    if (!bytes || bytes <= 0) return "0 B";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1_048_576).toFixed(1)} MB`;
    return `${(bytes / 1_073_741_824).toFixed(2)} GB`;
  };

  // State Dọn dẹp Dự án Lập trình (S06)
  const [devcleanScanning, setDevcleanScanning] = useState(false);
  const [devcleanRunId, setDevcleanRunId] = useState<number | null>(null);
  const [devcleanProgress, setDevcleanProgress] = useState<DevProgressDto | null>(null);
  const [devcleanProjectsList, setDevcleanProjectsList] = useState<DevProjectDto[]>([]);
  const [devcleanSelection, setDevcleanSelection] = useState<Record<string, boolean>>({});
  const [devcleanInactiveDays, setDevcleanInactiveDays] = useState(90);
  const [devcleanIncludeActive, setDevcleanIncludeActive] = useState(false);
  const [devcleanExecuting, setDevcleanExecuting] = useState(false);
  const [devcleanVolume, setDevcleanVolume] = useState<string>("C:");

  // State Thu gọn đĩa ảo WSL2 (S07)
  const [wslCompactV2] = useState<boolean>(true); // S07-AC-14: Cờ V2 bật mặc định
  const [wslDistros, setWslDistros] = useState<WslDistroDto[]>([]);
  const [wslLoading, setWslLoading] = useState<boolean>(false);
  const [wslAnalyses, setWslAnalyses] = useState<Record<string, WslUsageDto>>({});
  const [wslAnalyzing, setWslAnalyzing] = useState<Record<string, boolean>>({});
  const [wslPlanning, setWslPlanning] = useState<Record<string, boolean>>({});
  const [wslCompacting, setWslCompacting] = useState<boolean>(false);
  const [wslProgress, setWslProgress] = useState<WslProgressDto | null>(null);
  const [wslResult, setWslResult] = useState<WslResultDto | null>(null);
  const [wslConfirmPlan, setWslConfirmPlan] = useState<WslPlanDto | null>(null);
  const [wslConvertConfirmDistro, setWslConvertConfirmDistro] = useState<WslDistroDto | null>(null);
  const [wslConverting, setWslConverting] = useState<boolean>(false);
  const [wslRiskAcknowledged, setWslRiskAcknowledged] = useState<boolean>(false);

  // State Ứng dụng Khởi động & Dịch vụ (S08)
  const [startupV2] = useState<boolean>(true); // S08-AC-14: Cờ V2 bật mặc định
  const [startupItems, setStartupItems] = useState<StartupItemDto[]>([]);
  const [startupLoading, setStartupLoading] = useState<boolean>(false);
  const [startupToggling, setStartupToggling] = useState<Record<string, boolean>>({});
  const [services, setServices] = useState<ServiceItemDto[]>([]);
  const [servicesLoading, setServicesLoading] = useState<boolean>(false);
  const [servicesFilter, setServicesFilter] = useState<"all" | "third_party" | "microsoft">("all");
  const [servicesSearch, setServicesSearch] = useState<string>("");
  const [tasks, setTasks] = useState<TaskItemDto[]>([]);
  const [tasksLoading, setTasksLoading] = useState<boolean>(false);
  const [startupSubTab, setStartupSubTab] = useState<"startup" | "services" | "tasks" | "history">("startup");
  const [startupHistoryList, setStartupHistoryList] = useState<StartupChangeDto[]>([]);
  const [historyLoading, setHistoryLoading] = useState<boolean>(false);
  const [undoingChange, setUndoingChange] = useState<Record<string, boolean>>({});

  const refreshDrive = async () => {
    try {
      const data: DriveInfo = await invoke("get_drive_status");
      setDrive(data);
    } catch (e) {
      console.error("Lỗi lấy thông tin đĩa:", e);
    }
  };

  const refreshLicense = async () => {
    try {
      const lic: LicenseInfo = await invoke("get_license_info");
      setLicense(lic);
    } catch (e) {
      console.error("Lỗi lấy thông tin bản quyền:", e);
    }
  };

  useEffect(() => {
    refreshDrive();
    refreshLicense();
    const rafId = requestAnimationFrame(() => {
      void invoke("bench_mark", { event: "app_ready" }).catch(() => { });
    });
    return () => cancelAnimationFrame(rafId);
  }, []);

  // Listeners Dedupe S05
  useEffect(() => {
    let unlistenProg: UnlistenFn | null = null;
    let unlistenEst: UnlistenFn | null = null;

    const setupListeners = async () => {
      unlistenProg = await listen<DupProgressDto>("dup://progress", (event) => {
        setDupProgress(event.payload);
        if (event.payload.phase === "complete") {
          setDupScanning(false);
        }
      });
      unlistenEst = await listen<DupEstimateDto>("dup://estimate", (event) => {
        setDupEstimate(event.payload);
        setDupScanning(false);
      });
    };

    void setupListeners();

    return () => {
      if (unlistenProg) unlistenProg();
      if (unlistenEst) unlistenEst();
    };
  }, []);

  // Listener WSL Compact V2 (S07)
  useEffect(() => {
    let unlistenWsl: UnlistenFn | null = null;
    const setupWslListener = async () => {
      unlistenWsl = await listen<WslProgressDto>("wsl://progress", (event) => {
        setWslProgress(event.payload);
      });
    };
    void setupWslListener();
    return () => {
      if (unlistenWsl) unlistenWsl();
    };
  }, []);

  // Listener Cross-Volume Dedupe V2 (S05b)
  useEffect(() => {
    let unlistenDupx: UnlistenFn | null = null;
    const setupDupxListener = async () => {
      unlistenDupx = await listen<DupxProgressDto>("dupx://progress", (event) => {
        setDupxProgress(event.payload);
        if (event.payload.run_id > 0) {
          setDupxRunId(event.payload.run_id);
        }
        if (event.payload.phase === "complete") {
          setDupxScanning(false);
        }
      });
    };
    void setupDupxListener();
    return () => {
      if (unlistenDupx) unlistenDupx();
    };
  }, []);

  const loadDupGroupsPage = async (runId: number, page: number) => {
    try {
      const groups = await invoke<DupGroupDto[]>("dup_groups", {
        runId,
        page,
        pageSize: 20,
        sort: null,
      });
      setDupGroups(groups);
      setDupPage(page);
      if (groups.length > 0 && selectedGroupId === null) {
        void handleSelectGroup(runId, groups[0].group_id);
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tải danh sách nhóm trùng: ${err}`);
    }
  };

  const handleSelectGroup = async (runId: number, groupId: number) => {
    setSelectedGroupId(groupId);
    setLoadingMembers(true);
    try {
      const members = await invoke<DupMemberDto[]>("dup_members", {
        runId,
        groupId,
      });
      setGroupMembers(members);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tải thành viên nhóm: ${err}`);
    } finally {
      setLoadingMembers(false);
    }
  };

  const handleStartDupScan = async () => {
    setDupScanning(true);
    setDupEstimate(null);
    setDupPlan(null);
    setSelectedGroupId(null);
    setGroupMembers([]);
    setToastMsg("👯 Đang khởi chạy quy trình dò tìm tệp trùng ba tầng trên C:\\...");
    try {
      const summary = await invoke<DupRunSummaryDto>("dup_scan_start", {
        volume: "C:",
        minSize: 1,
        exclude: null,
        keepFolders: null,
        includeAppdata: false,
      });
      setDupSummary(summary);
      setDupRunId(summary.run_id);
      if (summary.state === "complete") {
        setToastMsg(
          `✅ Dò trùng hoàn tất: ${summary.groups_count} nhóm · Tiết kiệm được ${(
            summary.reclaimable_bytes / 1_048_576
          ).toFixed(2)} MB`
        );
        await loadDupGroupsPage(summary.run_id, 0);
      } else if (summary.state === "paused_estimate") {
        setToastMsg("⚠️ Phát hiện khối lượng quét Tầng 2 > 2 GiB, vui lòng xác nhận tiếp tục.");
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi quét tệp trùng: ${err}`);
    } finally {
      setDupScanning(false);
    }
  };

  const handleCancelDupScan = async () => {
    if (!dupRunId) return;
    try {
      await invoke("dup_scan_cancel", { runId: dupRunId });
      setToastMsg("⏹️ Đã gửi lệnh hủy quét tệp trùng.");
      setDupScanning(false);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi hủy quét: ${err}`);
    }
  };

  const handleContinueDupScan = async () => {
    if (!dupRunId) return;
    setDupScanning(true);
    setDupEstimate(null);
    setToastMsg("🚀 Đang tiếp tục băm mật mã BLAKE3 toàn tệp (Tầng 2)...");
    try {
      const summary = await invoke<DupRunSummaryDto>("dup_scan_continue", {
        runId: dupRunId,
      });
      setDupSummary(summary);
      if (summary.state === "complete") {
        setToastMsg(
          `✅ Dò trùng hoàn tất: ${summary.groups_count} nhóm · Tiết kiệm được ${(
            summary.reclaimable_bytes / 1_048_576
          ).toFixed(2)} MB`
        );
        await loadDupGroupsPage(summary.run_id, 0);
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tiếp tục quét: ${err}`);
    } finally {
      setDupScanning(false);
    }
  };

  const handleSetKeep = async (seq: number) => {
    if (!dupRunId || selectedGroupId === null) return;
    try {
      await invoke("dup_set_keep", {
        runId: dupRunId,
        groupId: selectedGroupId,
        keepSeqs: [seq],
      });
      setGroupMembers((prev) =>
        prev.map((m) => ({
          ...m,
          keep: m.seq === seq,
        }))
      );
      setToastMsg(`🛡️ Đã cập nhật bản giữ lại tất định cho nhóm.`);
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    }
  };

  const handleMakePlan = async () => {
    if (!dupRunId) return;
    setToastMsg("📋 Đang thẩm định hàng rào S04 và lập kế hoạch dọn dẹp...");
    try {
      const plan = await invoke<PlanDto>("dup_make_plan", {
        runId: dupRunId,
        groupIds: null,
      });
      setDupPlan(plan);
      setToastMsg(
        `✅ Kế hoạch dọn dẹp sẵn sàng: ${plan.totals.files} tệp sẽ chuyển vào Kho Cách Ly (Vault).`
      );
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    }
  };

  const handleExecuteDedupe = async () => {
    if (!dupPlan) return;
    setExecutingPlan(true);
    setToastMsg("🛡️ Đang thực thi chuyển tệp trùng thừa vào Kho Cách Ly (Vault)...");
    try {
      const summary = await invoke<BatchSummaryDto>("action_execute", {
        planId: dupPlan.plan_id,
        planHash: dupPlan.plan_hash,
        confirm: true,
      });
      if (summary.items_failed > 0 || summary.items_unverified > 0) {
        setToastMsg(
          `⚠️ Hoàn tất một phần: ${summary.items_moved} mục vào Vault (${(
            summary.bytes_moved / 1_048_576
          ).toFixed(1)} MB thực tế), ${summary.items_failed} lỗi, ${summary.items_unverified} chưa xác minh. Xem chi tiết tại Kho Cách Ly.`
        );
      } else {
        setToastMsg(
          `🎉 Dọn dẹp hoàn tất: ${summary.items_moved} tệp (${(
            summary.bytes_moved / 1_048_576
          ).toFixed(1)} MB thực tế) đã đưa vào Vault — có thể hoàn tác ở Lịch sử.`
        );
      }
      setDupPlan(null);
      if (dupRunId) {
        await loadDupGroupsPage(dupRunId, dupPage);
      }
      await refreshDrive();
    } catch (err) {
      setToastMsg(`❌ Lỗi thực thi dọn dẹp: ${err}`);
    } finally {
      setExecutingPlan(false);
    }
  };

  // S05b: Cross-Volume Deduplication Handlers
  const loadDupxVolumes = useCallback(async () => {
    try {
      const vols = await invoke<VolumeInfo[]>("dupx_volumes");
      setDupxVolumes(vols);
      const readyFixedVols = vols
        .filter((v) => v.drive_kind === "fixed" && v.has_complete_index)
        .map((v) => v.volume_key);
      if (readyFixedVols.length > 0) {
        setSelectedVolumes((prev) => {
          const filtered = prev.filter((k) => readyFixedVols.includes(k));
          return filtered.length > 0 ? filtered : readyFixedVols;
        });
      }
      // Khôi phục kết quả quét gần nhất từ SQLite nếu chưa có trên giao diện
      if (!dupxRunId) {
        try {
          const latest = await invoke<DupxRunSummaryDto | null>("dupx_latest_run");
          if (latest && latest.state === "complete" && latest.groups_found > 0) {
            setDupxSummary(latest);
            setDupxRunId(latest.run_id);
            await loadDupxGroupsPage(latest.run_id, 0);
            void loadDupxFolders(latest.run_id);
          }
        } catch (e) {
          console.warn("Could not restore latest dupx run:", e);
        }
      }
    } catch (err) {
      console.warn("Could not load dupx volumes:", err);
    }
  }, []);

  const handleIndexVolume = async (vol: string) => {
    setIndexingVolume(vol);
    setToastMsg(`🌳 Đang khởi chạy lập chỉ mục SQLite cho ổ ${vol}...`);
    try {
      await invoke<string>("index_scan_start", { volume: vol });
    } catch (err) {
      setIndexingVolume(null);
      setToastMsg(`⚠️ Lỗi khởi chạy index ổ ${vol}: ${err}`);
    }
  };

  const loadDupxGroupsPage = async (runId: number, page: number, sort = dupxSort) => {
    try {
      const groups = await invoke<DupxGroupDto[]>("dupx_groups", {
        runId,
        offset: page * 50,
        limit: 50,
        sort,
      });
      setDupxGroups(groups);
      setDupxPage(page);
      setSelectedDupxFileGroupIds(new Set());
      if (groups.length > 0) {
        setSelectedDupxGroupId(groups[0].group_id);
        await loadDupxGroupMembers(runId, groups[0].group_id);
      } else {
        setSelectedDupxGroupId(null);
        setDupxGroupMembers([]);
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tải danh sách nhóm trùng nhiều ổ: ${err}`);
    }
  };

  const loadDupxGroupMembers = async (runId: number, groupId: number) => {
    setLoadingDupxMembers(true);
    try {
      const members = await invoke<DupxMemberDto[]>("dupx_members", {
        runId,
        groupId,
      });
      setDupxGroupMembers(members);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tải chi tiết thành viên nhóm: ${err}`);
    } finally {
      setLoadingDupxMembers(false);
    }
  };

  const handleStartDupxScan = async () => {
    if (selectedVolumes.length === 0) {
      setToastMsg("⚠️ Vui lòng chọn ít nhất một ổ đĩa để quét tệp trùng.");
      return;
    }
    const unindexed = selectedVolumes.filter((key) => {
      const info = dupxVolumes.find((v) => v.volume_key === key);
      return info && !info.has_complete_index;
    });
    if (unindexed.length > 0) {
      setToastMsg(`⚠️ Ổ ${unindexed.join(", ")} chưa có chỉ mục (E-DUPX-003). Vui lòng bấm [⚡ Tạo index] trên thẻ ổ hoặc tại tab "Cây dung lượng & Treemap" trước khi quét.`);
      return;
    }
    setDupxScanning(true);
    setDupxPlans(null);
    setSelectedDupxGroupId(null);
    setDupxGroupMembers([]);
    setToastMsg(`👯 Đang khởi chạy quy trình dò tệp trùng xuyên ổ trên [${selectedVolumes.join(", ")}]...`);
    try {
      const summary = await invoke<DupxRunSummaryDto>("dupx_scan_start", {
        volumes: selectedVolumes,
        minSize: 1024,
        exclude: [],
        keepFolders: [],
        preferVolumes: preferVolume ? [preferVolume] : [],
        includeRemovable,
        threads: 2,
      });
      setDupxSummary(summary);
      setDupxRunId(summary.run_id);
      if (summary.state === "complete") {
        setToastMsg(
          `✅ Dò trùng xuyên ổ hoàn tất: ${summary.groups_found.toLocaleString()} nhóm · Tiết kiệm ${formatSize(summary.reclaimable_bytes)}.`
        );
        await loadDupxGroupsPage(summary.run_id, 0);
        void loadDupxFolders(summary.run_id);
      } else if (summary.state === "cancelled") {
        setToastMsg("⏹️ Quét tệp trùng xuyên ổ đã hủy an toàn.");
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi quét tệp trùng xuyên ổ: ${err}`);
    } finally {
      setDupxScanning(false);
    }
  };

  const handleCancelDupxScan = async () => {
    try {
      await invoke("dupx_scan_cancel", { runId: dupxRunId || 0 });
      setToastMsg("⏹️ Đã gửi tín hiệu dừng quét tệp trùng xuyên ổ.");
      setDupxScanning(false);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi hủy quét: ${err}`);
    }
  };

  const handleDupxToggleKeep = async (seq: number) => {
    if (!dupxRunId || selectedDupxGroupId === null) return;
    const target = dupxGroupMembers.find((m) => m.seq === seq);
    if (!target) return;

    const currentKeepSeqs = dupxGroupMembers.filter((m) => m.keep).map((m) => m.seq);
    let nextKeepSeqs: number[];

    if (target.keep) {
      if (currentKeepSeqs.length <= 1) {
        setToastMsg("🛡️ Phải giữ lại ít nhất 1 bản gốc trong nhóm để tránh mất dữ liệu.");
        return;
      }
      nextKeepSeqs = currentKeepSeqs.filter((s) => s !== seq);
    } else {
      nextKeepSeqs = [...currentKeepSeqs, seq];
    }

    try {
      await invoke("dupx_set_keep", {
        runId: dupxRunId,
        groupId: selectedDupxGroupId,
        keepSeqs: nextKeepSeqs,
      });
      setDupxGroupMembers((prev) =>
        prev.map((m) => ({
          ...m,
          keep: nextKeepSeqs.includes(m.seq),
        }))
      );
      setToastMsg(
        target.keep
          ? "🗑️ Đã đánh dấu xóa bản sao này (có thể khôi phục trong Kho Cách Ly)."
          : "🛡️ Đã đánh dấu giữ lại bản này."
      );
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    }
  };

  const handleDupxSetPrefer = async (vol: string) => {
    const nextPref = preferVolume === vol ? "" : vol;
    setPreferVolume(nextPref);
    if (!dupxRunId) return;
    try {
      await invoke("dupx_set_prefer_volumes", {
        runId: dupxRunId,
        prefer: nextPref ? [nextPref] : [],
      });
      setToastMsg(`🛡️ Đã cập nhật quy tắc ưu tiên giữ ổ ${nextPref || "Mỗi ổ 1 bản"}`);
      await loadDupxGroupsPage(dupxRunId, dupxPage);
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    }
  };

  const handleDupxMakePlans = async (groupIds?: number[]) => {
    if (!dupxRunId || makingDupxPlans) return;
    setMakingDupxPlans(true);
    setToastMsg(
      groupIds && groupIds.length === 1
        ? `📋 Đang chuẩn bị kế hoạch xóa bản thừa cho nhóm #${groupIds[0]}...`
        : "📋 Đang thẩm định an toàn và lập kế hoạch dọn dẹp theo từng ổ..."
    );
    try {
      const plans = await invoke<PlanDto[]>("dupx_make_plans", {
        runId: dupxRunId,
        groupIds: groupIds ?? null,
      });
      setDupxPlans(plans);
      const totalFiles = plans.reduce((acc, p) => acc + p.totals.files, 0);
      setToastMsg(`✅ Sẵn sàng ${plans.length} kế hoạch an toàn (${totalFiles} tệp thừa).`);
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    } finally {
      setMakingDupxPlans(false);
    }
  };

  const loadDupxFolders = async (runId: number, prefVol = preferVolume) => {
    setLoadingDupxFolders(true);
    try {
      const folders = await invoke<DupxFolderGroup[]>("dupx_scan_folders", {
        runId,
        preferVolumes: prefVol ? [prefVol] : [],
      });
      setDupxFolders(folders);
      setSelectedFolderGroupIds(new Set());
      if (folders.length > 0) {
        setSelectedFolderGroupId(folders[0].folder_group_id);
      } else {
        setSelectedFolderGroupId(null);
      }
    } catch (err) {
      setToastMsg(`⚠️ Lỗi phân tích thư mục trùng: ${err}`);
    } finally {
      setLoadingDupxFolders(false);
    }
  };

  const handleToggleFolderKeep = (folderGroupId: number, seq: number) => {
    setDupxFolders((prev) =>
      prev.map((fg) => {
        if (fg.folder_group_id !== folderGroupId) return fg;
        const target = fg.copies.find((c) => c.seq === seq);
        if (!target) return fg;
        const keptCount = fg.copies.filter((c) => c.keep).length;
        if (target.keep && keptCount <= 1) {
          setToastMsg("🛡️ Phải giữ lại ít nhất 1 thư mục gốc trong nhóm.");
          return fg;
        }
        const nextCopies = fg.copies.map((c) =>
          c.seq === seq ? { ...c, keep: !c.keep } : c
        );
        const delCount = nextCopies.filter((c) => !c.keep).length;
        return {
          ...fg,
          copies: nextCopies,
          reclaimable_bytes: fg.total_bytes * delCount,
        };
      })
    );
  };

  const handleDupxMakeFolderPlans = async (deletePaths: string[]) => {
    if (deletePaths.length === 0 || makingDupxPlans) return;
    setMakingDupxPlans(true);
    setToastMsg(`📁 Đang chuẩn bị kế hoạch chuyển ${deletePaths.length} thư mục trùng vào Kho Cách Ly...`);
    try {
      const plans = await invoke<PlanDto[]>("dupx_make_folder_plans", {
        deletePaths,
      });
      setPendingDeletedFolderPaths(deletePaths);
      setDupxPlans(plans);
      setToastMsg(`✅ Sẵn sàng dọn ${deletePaths.length} thư mục trùng qua Kho Cách Ly.`);
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    } finally {
      setMakingDupxPlans(false);
    }
  };

  const loadInstalledApps = async (hidden = includeHiddenApps) => {
    setLoadingApps(true);
    try {
      const list = await invoke<InstalledAppDto[]>("uninstall_list", {
        includeHidden: hidden,
      });
      setInstalledApps(list);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi tải danh sách ứng dụng: ${err}`);
    } finally {
      setLoadingApps(false);
    }
  };

  const handlePrepareUninstall = async (appId: string, silent = false) => {
    setS11Leftovers(null);
    setLastNotCompletedAppId(null);
    try {
      const plan = await invoke<UninstallPlanDto>("uninstall_plan", {
        appId,
        silent,
      });
      setActiveUninstallPlan(plan);
    } catch (err) {
      setToastMsg(`⚠️ ${err}`);
    }
  };

  const handleRunUninstall = async () => {
    if (!activeUninstallPlan) return;
    const plan = activeUninstallPlan;
    setUninstallRunningState("launching");
    setToastMsg(`⏳ Đang khởi chạy trình gỡ cài đặt gốc của ${plan.app_name}...`);
    try {
      const res = await invoke<{ app_id: string; state: string; key_removed: boolean; message: string }>("uninstall_run", {
        planId: plan.plan_id,
        planHash: plan.plan_hash,
        confirm: true,
        appId: plan.app_id,
      });
      setActiveUninstallPlan(null);
      setUninstallRunningState(null);
      if (res.key_removed) {
        setToastMsg(`✅ ${res.message}`);
        await loadInstalledApps();
        await handleScanS11Leftovers(plan.app_id);
      }
    } catch (err) {
      const errStr = String(err);
      setActiveUninstallPlan(null);
      setUninstallRunningState(null);
      if (errStr.includes("E-UNI-005")) {
        setLastNotCompletedAppId(plan.app_id);
        setToastMsg("⚠️ Gỡ cài đặt chưa hoàn tất hoặc bị hủy (khóa Uninstall vẫn còn).");
      } else {
        setToastMsg(`⚠️ ${errStr}`);
      }
    }
  };

  const handleScanS11Leftovers = async (appId: string) => {
    setLoading(true);
    try {
      const res = await invoke<LeftoversDto>("leftovers_scan", { appId });
      setS11Leftovers(res);
      const preselected = new Set(
        res.candidates.filter((c) => c.default_selected).map((c) => c.path)
      );
      setSelectedS11Leftovers(preselected);
      setLastNotCompletedAppId(null);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi quét tàn dư: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  const handleCleanS11Leftovers = async () => {
    if (!s11Leftovers || selectedS11Leftovers.size === 0) return;
    setLoading(true);
    try {
      const selection = s11Leftovers.candidates
        .filter((c) => selectedS11Leftovers.has(c.path))
        .map((c) => ({
          path: c.path,
          is_install_location: c.root === "InstallLocation",
        }));
      const plan = await invoke<PlanDto>("leftovers_make_plan", {
        selection,
        mode: "vault",
      });
      const summary = await invoke<BatchSummaryDto>("action_execute", {
        planId: plan.plan_id,
        planHash: plan.plan_hash,
        confirm: true,
      });
      setToastMsg(`🛡️ Đã chuyển ${summary.items_moved} thư mục tàn dư (${formatSize(summary.bytes_moved)}) vào Kho Cách Ly an toàn.`);
      setS11Leftovers(null);
      setSelectedS11Leftovers(new Set());
      await refreshDrive();
    } catch (err) {
      setToastMsg(`⚠️ Lỗi dọn tàn dư: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  const handleExecuteDupxPlans = async () => {
    if (!dupxPlans || dupxPlans.length === 0) return;
    setExecutingDupxPlans(true);
    try {
      let totalMoved = 0;
      let totalBytes = 0;
      let totalFailed = 0;
      let totalUnverified = 0;
      for (const p of dupxPlans) {
        setToastMsg(`🛡️ Đang thực thi dọn dẹp an toàn trên ổ ${p.volume_key}...`);
        const summary = await invoke<BatchSummaryDto>("action_execute", {
          planId: p.plan_id,
          planHash: p.plan_hash,
          confirm: true,
        });
        totalMoved += summary.items_moved;
        totalBytes += summary.bytes_moved;
        totalFailed += summary.items_failed;
        totalUnverified += summary.items_unverified;
      }

      if (pendingDeletedFolderPaths.length > 0 && dupxRunId) {
        await invoke("dupx_prune_deleted_folders", {
          runId: dupxRunId,
          deletedPaths: pendingDeletedFolderPaths,
        });
        setPendingDeletedFolderPaths([]);
        const latest = await invoke<DupxRunSummaryDto | null>("dupx_latest_run");
        if (latest) {
          setDupxSummary(latest);
        }
        await loadDupxFolders(dupxRunId);
      }

      if (totalFailed > 0 || totalUnverified > 0) {
        setToastMsg(
          `⚠️ Hoàn tất một phần: ${totalMoved} mục vào Kho Cách Ly (${formatSize(totalBytes)} thực tế), ${totalFailed} lỗi, ${totalUnverified} chưa xác minh — kiểm tra tại Lịch sử.`
        );
      } else {
        setToastMsg(
          `🎉 Dọn dẹp hoàn tất: ${totalMoved} mục (${formatSize(totalBytes)} thực tế) đã chuyển vào Kho Cách Ly — có thể hoàn tác.`
        );
      }
      setDupxPlans(null);
      if (dupxRunId) {
        await loadDupxGroupsPage(dupxRunId, dupxPage);
      }
      await refreshDrive();
    } catch (err) {
      setToastMsg(`❌ Lỗi thực thi kế hoạch: ${err}`);
    } finally {
      setExecutingDupxPlans(false);
    }
  };

  useEffect(() => {
    void loadDupxVolumes();
  }, [loadDupxVolumes]);

  useEffect(() => {
    if (activeCleanerPage === "duplicates" || activeCleanerPage === "disk_tree" || activeCleanerPage === "dev_clean") {
      void loadDupxVolumes();
    }
  }, [activeCleanerPage, loadDupxVolumes]);

  // 1. Quét Smart Clean V2 (15 System + 14 App Rules)
  const handleSmartScan = async () => {
    setLoading(true);
    setToastMsg("🔍 Đang áp dụng 283 Quy tắc Smart Clean V2 và rà soát hệ thống...");
    try {
      const candidates: CleanCandidate[] = await invoke("scan_smart_clean");
      setSmartCandidates(candidates);
      const allIds = new Set(candidates.map((c) => c.id));
      setSelectedIds(allIds);
      const totalMb = candidates.reduce((acc, c) => acc + c.size_bytes, 0) / 1_048_576;
      setToastMsg(`✅ Quét hoàn tất! Phát hiện ${candidates.length} mục có thể giải phóng (${totalMb.toFixed(1)} MB).`);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi quét: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  // 2. Thực thi dọn dẹp hàng loạt vào Thùng rác
  const handleExecuteCleanSelected = async () => {
    if (selectedIds.size === 0) {
      setToastMsg("⚠️ Vui lòng chọn ít nhất một mục để dọn dẹp.");
      return;
    }
    setLoading(true);
    setToastMsg("🛡️ SafetyShield đang thẩm định & đưa vào Windows Recycle Bin (Zero Fake Restore)...");
    try {
      const selectedCandidates = smartCandidates.filter((c) => selectedIds.has(c.id));
      const pathsArray = Array.from(new Set(selectedCandidates.map((c) => c.path)));
      const report: CleanExecutionReport = await invoke("execute_clean_items", { paths: pathsArray });
      const freedMb = (report.total_freed_bytes / 1_048_576).toFixed(1);
      let msg = `✅ Đã giải phóng thành công ${freedMb} MB (${report.cleaned_count} mục). Biên lai: ${report.session_id}`;
      if (report.errors && report.errors.length > 0) {
        msg += ` (Đã bỏ qua an toàn ${report.errors.length} tệp đang mở)`;
      }
      setToastMsg(msg);
      await refreshDrive();
      // Loại bỏ các mục đã xóa
      setSmartCandidates((prev) => prev.filter((c) => !selectedIds.has(c.id)));
      setSelectedIds(new Set());
    } catch (err) {
      setToastMsg(`❌ Lỗi thực thi: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  const loadIndexedRootTreemap = useCallback(async (targetVolume = treeVolume, knownStatus?: IndexStatusDto) => {
    try {
      const status = knownStatus ?? (await invoke<IndexStatusDto>("index_status", { volume: targetVolume }));
      setIndexStatus(status);
      try {
        const avail = await invoke<FastScanAvailabilityDto>("index_fast_scan_available", { volume: targetVolume });
        setHelperState(avail.helper_state);
      } catch {
        // ignore
      }
      if (status.scan_state === "running") {
        setIndexScanning(true);
        return false;
      }
      if (status.scan_state === "complete") {
        const nodes = await invoke<TreemapNodeDto[]>("index_treemap", {
          volume: targetVolume,
          dirId: null,
          maxNodes: 300,
        });
        const rootPath = targetVolume.endsWith("\\") ? targetVolume : `${targetVolume}\\`;
        setTreeData({
          id: 0,
          name: rootPath,
          path: rootPath,
          size: status.bytes,
          files: status.files,
          is_dir: true,
          children: mapTreemapNodes(rootPath, nodes),
        });
        return true;
      }
      setTreeData(null);
      return false;
    } catch (err) {
      setTreeData(null);
      setToastMsg(`⚠️ Không thể đọc index ${targetVolume}: ${err}`);
      return false;
    }
  }, [treeVolume]);

  useEffect(() => {
    if (!indexEnabled) return;
    let active = true;
    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      const uProg = await listen<IndexProgressEvent>("index://progress", (event) => {
        if (!active) return;
        setIndexScanning(true);
        setIndexProgress(event.payload);
        const gb = (event.payload.bytes / (1024 * 1024 * 1024)).toFixed(2);
        setToastMsg(
          `⏳ Đang lập chỉ mục ${event.payload.volume}\\: ${event.payload.files.toLocaleString()} tệp · ${event.payload.dirs.toLocaleString()} thư mục (${gb} GB)...`
        );
      });
      const uDone = await listen<IndexDoneEvent>("index://done", async (event) => {
        if (!active) return;
        setIndexScanning(false);
        setLoading(false);
        setIndexProgress(null);
        setIndexingVolume(null);
        void loadDupxVolumes();
        if (event.payload.volume === treeVolume) {
          await loadIndexedRootTreemap(treeVolume);
        }
        setToastMsg(
          `✅ Lập chỉ mục ${event.payload.volume}\\ hoàn tất (${event.payload.files.toLocaleString()} tệp · ${formatSize(event.payload.bytes)} · ${formatDurationHms(event.payload.elapsed_ms)}).`
        );
      });
      const uErr = await listen<IndexErrorEvent>("index://error", (event) => {
        if (!active) return;
        setIndexScanning(false);
        setLoading(false);
        setIndexProgress(null);
        setIndexingVolume(null);
        setToastMsg(`⚠️ ${event.payload.code}: ${event.payload.message}`);
      });
      const uRef = await listen<IndexRefreshedEvent>("index://refreshed", async (event) => {
        if (!active) return;
        setIndexScanning(false);
        setLoading(false);
        setIndexProgress(null);
        if (event.payload.volume === treeVolume) {
          await loadIndexedRootTreemap(treeVolume);
        }
        setToastMsg(
          `✅ Index ${event.payload.volume}\\ đã làm mới (${event.payload.mode === "delta" ? "Delta USN" : "Quét lại toàn phần"} · ${event.payload.applied.toLocaleString()} mục · ${(event.payload.duration_ms / 1000).toFixed(2)}s).`
        );
      });
      if (active) {
        unlisteners.push(uProg, uDone, uErr, uRef);
      } else {
        uProg();
        uDone();
        uErr();
        uRef();
      }
    };

    void setup();
    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [indexEnabled, loadIndexedRootTreemap, loadDupxVolumes, treeVolume]);

  useEffect(() => {
    if (activeCleanerPage === "disk_tree" && indexEnabled) {
      void loadIndexedRootTreemap(treeVolume);
    }
  }, [activeCleanerPage, indexEnabled, loadIndexedRootTreemap, treeVolume]);

  // 3. Quét Cây thư mục & Treemap 60 FPS
  const handleScanTree = async () => {
    const targetVol = treeVolume;
    const rootPath = targetVol.endsWith("\\") ? targetVol : `${targetVol}\\`;
    if (!indexEnabled) {
      setLoading(true);
      setToastMsg(`🌳 Rayon đang quét song song đa luồng cấu trúc ${rootPath}...`);
      try {
        await invoke("bench_mark", { event: "scan_requested", target: targetVol }).catch(() => { });
        const node: TreeNode = await invoke("scan_disk_tree", { path: rootPath, maxDepth: 2 });
        setTreeData(node);
        setToastMsg(`✅ Quét cây thư mục thành công! Dung lượng phân tích: ${(node.size / (1024 * 1024 * 1024)).toFixed(2)} GB`);
      } catch (err) {
        setToastMsg(`⚠️ Lỗi quét cây đĩa: ${err}`);
      } finally {
        setLoading(false);
      }
      return;
    }

    setLoading(true);
    setIndexScanning(true);
    setIndexProgress(null);
    setToastMsg(`🌳 Đang khởi chạy lập chỉ mục SQLite cho ${targetVol}...`);
    try {
      await invoke("bench_mark", { event: "scan_requested", target: targetVol }).catch(() => { });
      await invoke<string>("index_scan_start", { volume: targetVol });
    } catch (err) {
      setIndexScanning(false);
      setLoading(false);
      setToastMsg(`⚠️ Lỗi quét index ${targetVol}: ${err}`);
    }
  };

  const handleCancelIndexScan = async () => {
    const targetVol = indexingVolume || treeVolume;
    try {
      await invoke<string>("index_scan_cancel", { volume: targetVol });
      setToastMsg(`⏹️ Đã gửi yêu cầu hủy phiên quét ${targetVol}...`);
    } catch (err) {
      setToastMsg(`⚠️ Không thể hủy phiên quét: ${err}`);
    }
  };

  const handleIndexRefresh = async () => {
    if (loading || indexScanning) return;
    const targetVol = treeVolume;
    setLoading(true);
    setIndexScanning(true);
    setIndexProgress(null);
    setToastMsg(`⚡ Đang làm mới nhanh ${targetVol} qua USN Journal...`);
    try {
      const res = await invoke<IndexRefreshDto>("index_refresh", { volume: targetVol });
      setToastMsg(
        `✅ Làm mới hoàn tất (${res.mode === "delta" ? "Delta USN" : "Quét lại toàn phần"} · ${res.applied.toLocaleString()} mục · ${(res.duration_ms / 1000).toFixed(2)}s)`
      );
      await loadIndexedRootTreemap(targetVol);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi làm mới ${targetVol}: ${err}`);
    } finally {
      setIndexScanning(false);
      setLoading(false);
    }
  };

  const handleTreemapDrillDown = useCallback(
    async (node: TreeNode): Promise<TreeNode[] | null> => {
      if (!indexEnabled || !node.is_dir || typeof node.id !== "number" || node.id <= 0) {
        return null;
      }
      try {
        const children = await invoke<TreemapNodeDto[]>("index_treemap", {
          volume: treeVolume,
          dirId: node.id,
          maxNodes: 300,
        });
        return mapTreemapNodes(node.path, children);
      } catch (err) {
        setToastMsg(`⚠️ Không thể tải thư mục con: ${err}`);
        return null;
      }
    },
    [indexEnabled, treeVolume]
  );

  // S06 DevClean V2 Handlers
  const selectByConfidence = (level: "all" | "high" | "medium" | "none" | "level1" | "level2") => {
    if (level === "none") {
      setDevcleanSelection({});
      return;
    }
    const newSel: Record<string, boolean> = {};
    devcleanProjectsList.forEach((p) => {
      p.artifacts.forEach((a) => {
        const isLockedG03 = a.warnings.some((w) => w.includes("G03"));
        if (isLockedG03) return;
        const artLevel = a.level ?? 2;
        if (level === "level1") {
          if (artLevel === 1) newSel[`${p.root}::${a.rel_path}`] = true;
        } else if (level === "level2") {
          if (
            artLevel === 2 &&
            a.lock_strength === "strong" &&
            !a.has_release_artifacts &&
            p.git_state !== "dirty"
          ) {
            newSel[`${p.root}::${a.rel_path}`] = true;
          }
        } else if (level === "all") {
          newSel[`${p.root}::${a.rel_path}`] = true;
        } else if (level === "high" && a.confidence === "high") {
          newSel[`${p.root}::${a.rel_path}`] = true;
        } else if (level === "medium" && (a.confidence === "high" || a.confidence === "medium")) {
          newSel[`${p.root}::${a.rel_path}`] = true;
        }
      });
    });
    setDevcleanSelection(newSel);
  };

  const handleDevcleanScan = async () => {
    const volInfo = dupxVolumes.find((v) => v.volume_key === devcleanVolume);
    if (volInfo && !volInfo.has_complete_index) {
      setToastMsg(`⚠️ Ổ ${devcleanVolume} chưa có chỉ mục SQLite (E-DEV-001). Vui lòng bấm [⚡ Tạo index cho ${devcleanVolume}] trước khi quét.`);
      return;
    }
    setDevcleanScanning(true);
    setDevcleanProgress(null);
    setToastMsg(`💻 Đang khởi động quét dự án lập trình ổ ${devcleanVolume} qua index SQLite...`);
    try {
      const unlisten = await listen<DevProgressDto>("devclean://progress", async (event) => {
        setDevcleanProgress(event.payload);
        if (event.payload.phase === "complete") {
          unlisten();
          try {
            const projs: DevProjectDto[] = await invoke("devclean_projects", {
              runId: event.payload.run_id,
              page: 0,
              pageSize: 100,
              sort: "bytes_desc",
            });
            setDevcleanProjectsList(projs);
            // Pre-select high confidence items
            // Pre-select safe Level 1 items only (Tỉa nhẹ)
            const initialSel: Record<string, boolean> = {};
            projs.forEach((p) => {
              p.artifacts.forEach((a) => {
                const isLockedG03 = a.warnings.some((w) => w.includes("G03"));
                if (!isLockedG03 && (a.level ?? 2) === 1) {
                  initialSel[`${p.root}::${a.rel_path}`] = true;
                }
              });
            });
            setDevcleanSelection(initialSel);
            setToastMsg(`✅ Hoàn tất quét ổ ${devcleanVolume}! Phát hiện ${projs.length} dự án có rác lập trình.`);
          } catch (fetchErr) {
            setToastMsg(`⚠️ Lỗi tải danh sách dự án: ${fetchErr}`);
          } finally {
            setDevcleanScanning(false);
          }
        }
      });

      const res: { run_id: number } = await invoke("devclean_scan_start", {
        volume: devcleanVolume,
        inactiveDays: devcleanInactiveDays,
        includeActive: devcleanIncludeActive,
        ecosystems: [],
        checkGit: true,
      });
      setDevcleanRunId(res.run_id);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi khởi động quét ổ ${devcleanVolume}: ${err}`);
      setDevcleanScanning(false);
    }
  };

  const handleDevcleanCancel = async () => {
    if (devcleanRunId !== null) {
      try {
        await invoke("devclean_scan_cancel", { runId: devcleanRunId });
        setToastMsg("⏹️ Đã yêu cầu dừng quét DevClean.");
      } catch (err) {
        setToastMsg(`⚠️ Lỗi dừng quét: ${err}`);
      }
    }
    setDevcleanScanning(false);
  };

  const handleDevcleanExecute = async (purgeImmediately: boolean) => {
    if (devcleanRunId === null) return;

    // Group selected artifacts by project root
    const map: Record<string, string[]> = {};
    Object.entries(devcleanSelection).forEach(([key, isSelected]) => {
      if (!isSelected) return;
      const [root, rel] = key.split("::");
      if (!map[root]) map[root] = [];
      map[root].push(rel);
    });

    const selection: DevSelectionDto[] = Object.entries(map).map(([project_root, rel_paths]) => ({
      project_root,
      rel_paths,
    }));

    if (selection.length === 0) {
      setToastMsg("⚠️ Chưa chọn thư mục rác nào để dọn dẹp!");
      return;
    }

    setDevcleanExecuting(true);
    setToastMsg("⏳ Đang lập kế hoạch an toàn S04 cho các mục đã chọn...");
    try {
      const plan: PlanDto = await invoke("devclean_make_plan", {
        runId: devcleanRunId,
        selection,
      });

      const execRes: { batch_id: string; items_moved: number } = await invoke("action_execute", {
        planId: plan.plan_id,
        planHash: plan.plan_hash,
        confirm: true,
      });

      if (purgeImmediately) {
        await invoke("action_purge", {
          batchId: execRes.batch_id,
          confirm: true,
        });
        setToastMsg(`⚡ Đã giải phóng ngay ${(plan.totals.bytes_reclaimable_on_purge / 1048576).toFixed(1)} MB từ ${execRes.items_moved} thư mục rác!`);
      } else {
        setToastMsg(`📦 Đã chuyển ${execRes.items_moved} thư mục dự án vào Kho cách ly an toàn (Batch: ${execRes.batch_id})!`);
      }

      // Remove cleaned artifacts from state immediately so UI reflects accurate clean state
      setDevcleanProjectsList((prevList) => {
        return prevList
          .map((p) => {
            const remainingArtifacts = p.artifacts.filter(
              (a) => !devcleanSelection[`${p.root}::${a.rel_path}`]
            );
            return {
              ...p,
              artifacts: remainingArtifacts,
              total_bytes: remainingArtifacts.reduce((sum, a) => sum + a.bytes, 0),
              total_files: remainingArtifacts.reduce((sum, a) => sum + a.files, 0),
            };
          })
          .filter((p) => p.artifacts.length > 0);
      });
      setDevcleanSelection({});
      await handleLoadVaultBatches();
    } catch (err) {
      const errMsg = String(err);
      if (
        errMsg.includes("Không còn thư mục rác nào tồn tại") ||
        errMsg.includes("Project root directory no longer exists on disk") ||
        errMsg.includes("Target artifact directory does not exist") ||
        errMsg.includes("candidate is no longer valid")
      ) {
        setToastMsg("ℹ️ Các thư mục rác đã chọn không còn tồn tại trên đĩa (đã được dọn dẹp trước đó). Đang tự động làm mới danh sách...");
        // Xóa ngay các mục đã chọn khỏi danh sách hiển thị
        setDevcleanProjectsList((prevList) => {
          return prevList
            .map((p) => {
              const remainingArtifacts = p.artifacts.filter(
                (a) => !devcleanSelection[`${p.root}::${a.rel_path}`]
              );
              return {
                ...p,
                artifacts: remainingArtifacts,
                total_bytes: remainingArtifacts.reduce((sum, a) => sum + a.bytes, 0),
                total_files: remainingArtifacts.reduce((sum, a) => sum + a.files, 0),
              };
            })
            .filter((p) => p.artifacts.length > 0);
        });
        setDevcleanSelection({});
        setTimeout(() => {
          void handleDevcleanScan();
        }, 500);
      } else {
        setToastMsg(`⚠️ Lỗi thực thi dọn dẹp: ${err}`);
      }
    } finally {
      setDevcleanExecuting(false);
    }
  };

  // Legacy alias
  const handleScanDev = handleDevcleanScan;

  // ---------------------------------------------------------------------------
  // S07: Handlers Thu gọn đĩa ảo WSL2 (Compact V2)
  // ---------------------------------------------------------------------------
  const handleLoadWslDistros = async () => {
    setWslLoading(true);
    try {
      const distros = await invoke<WslDistroDto[]>("wsl_list");
      setWslDistros(distros);
    } catch (e) {
      setToastMsg(`⚠️ Không thể đọc danh sách WSL: ${e}`);
    } finally {
      setWslLoading(false);
    }
  };

  const handleWslAnalyze = async (distro: WslDistroDto) => {
    setWslAnalyzing((prev) => ({ ...prev, [distro.id]: true }));
    setToastMsg(`🔍 Đang khởi động và đo dung lượng bên trong ${distro.name}...`);
    try {
      const usage = await invoke<WslUsageDto>("wsl_analyze", { id: distro.name, consent: true });
      setWslAnalyses((prev) => ({ ...prev, [distro.id]: usage }));
      const reclaimGb = (Math.max(0, distro.vhdx_bytes - usage.used_bytes) / 1073741824).toFixed(2);
      setToastMsg(`✅ Phân tích xong ${distro.name}: thực dùng ${formatSize(usage.used_bytes)} / ${formatSize(usage.total_bytes)} (ước tính giải phóng ~${reclaimGb} GB)`);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi phân tích ${distro.name}: ${e}`);
    } finally {
      setWslAnalyzing((prev) => ({ ...prev, [distro.id]: false }));
    }
  };

  const handleWslPlan = async (distro: WslDistroDto) => {
    setWslPlanning((prev) => ({ ...prev, [distro.id]: true }));
    setToastMsg(`📋 Đang lập kế hoạch an toàn thu gọn ${distro.name}...`);
    try {
      const plan = await invoke<WslPlanDto>("wsl_compact_plan", { id: distro.id, trim: true });
      setWslConfirmPlan(plan);
      setToastMsg(`✅ Đã lập kế hoạch thu gọn cho ${distro.name}!`);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi lập kế hoạch ${distro.name}: ${e}`);
    } finally {
      setWslPlanning((prev) => ({ ...prev, [distro.id]: false }));
    }
  };

  const handleWslExecuteCompact = async () => {
    if (!wslConfirmPlan) return;
    const plan = wslConfirmPlan;
    setWslCompacting(true);
    setWslProgress({ phase: "prepare", message: "Đang khởi tạo quyền Administrator và kiểm tra đĩa ảo..." });
    setToastMsg(`⏳ Đang thu gọn đĩa ${plan.distro_name}... Vui lòng không tắt máy hoặc ngắt kết nối.`);
    try {
      const res = await invoke<WslResultDto>("wsl_compact_execute", {
        planId: plan.plan_id,
        planHash: plan.plan_hash,
        confirm: true,
      });
      setWslResult(res);
      setWslConfirmPlan(null);
      const freedGb = (res.reclaimed_bytes / 1073741824).toFixed(2);
      setToastMsg(`🎉 Thu gọn thành công ${res.distro_name}! Giải phóng ${freedGb} GB trong ${(res.duration_ms / 1000).toFixed(1)}s`);
      await handleLoadWslDistros();
      await refreshDrive();
    } catch (e) {
      setToastMsg(`❌ Lỗi thu gọn ${plan.distro_name}: ${e}`);
    } finally {
      setWslCompacting(false);
    }
  };

  const handleWslConvertNonsparse = async () => {
    if (!wslConvertConfirmDistro) return;
    const distro = wslConvertConfirmDistro;
    setWslConverting(true);
    setToastMsg(`⏳ Đang chuyển ${distro.name} về đĩa thường (non-sparse)...`);
    try {
      await invoke("wsl_convert_nonsparse", { id: distro.name, confirm: true });
      setToastMsg(`✅ Đã chuyển ${distro.name} về đĩa thường thành công!`);
      setWslConvertConfirmDistro(null);
      await handleLoadWslDistros();
    } catch (e) {
      setToastMsg(`⚠️ Lỗi chuyển đĩa thường ${distro.name}: ${e}`);
    } finally {
      setWslConverting(false);
    }
  };

  // S08: Trình xử lý Ứng dụng Khởi động & Dịch vụ
  const handleLoadStartupItems = async () => {
    setStartupLoading(true);
    try {
      const items: StartupItemDto[] = await invoke("startup_list");
      setStartupItems(items);
      setToastMsg(`✅ Đã tải ${items.length} mục khởi động hệ thống.`);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi tải mục khởi động: ${e}`);
    } finally {
      setStartupLoading(false);
    }
  };

  const handleToggleStartup = async (item: StartupItemDto) => {
    // S08-AC-04: Cấm tắt mục keep
    if (item.recommendation === "keep" && item.state === "enabled") {
      setToastMsg("🛡️ E-STU-001: Mục được đánh dấu 'keep' (bảo vệ hệ thống thiết yếu), cấm tắt!");
      return;
    }
    if (!item.can_toggle || item.state === "unknown") {
      setToastMsg("⚠️ Mục có cấu trúc DWORD lạ/hỏng, không hỗ trợ bật/tắt an toàn.");
      return;
    }

    const nextEnabled = item.state !== "enabled";
    setStartupToggling((prev) => ({ ...prev, [item.id]: true }));
    try {
      const change: StartupChangeDto = await invoke("startup_set_enabled", {
        itemId: item.id,
        enabled: nextEnabled,
        expectedState: item.state,
      });
      setToastMsg(`✅ Đã ${change.action === "enable" ? "bật" : "tắt"} '${item.name}' thành công!`);
      await handleLoadStartupItems();
    } catch (e: any) {
      const errStr = String(e);
      if (errStr.includes("E-STU-003")) {
        setToastMsg(`⚠️ E-STU-003: Trạng thái của '${item.name}' đã thay đổi bên ngoài. Đang đồng bộ lại...`);
        await handleLoadStartupItems();
      } else {
        setToastMsg(`❌ Lỗi thao tác '${item.name}': ${errStr}`);
      }
    } finally {
      setStartupToggling((prev) => ({ ...prev, [item.id]: false }));
    }
  };

  const handleLoadServices = async () => {
    setServicesLoading(true);
    try {
      const list: ServiceItemDto[] = await invoke("services_list");
      setServices(list);
      setToastMsg(`✅ Đã nạp ${list.length} dịch vụ Windows.`);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi đọc dịch vụ: ${e}`);
    } finally {
      setServicesLoading(false);
    }
  };

  const handleLoadTasks = async () => {
    setTasksLoading(true);
    try {
      const list: TaskItemDto[] = await invoke("tasks_list");
      setTasks(list);
      setToastMsg(`✅ Đã nạp ${list.length} tác vụ lập lịch.`);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi đọc tác vụ: ${e}`);
    } finally {
      setTasksLoading(false);
    }
  };

  const handleLoadStartupHistory = async () => {
    setHistoryLoading(true);
    try {
      const list: StartupChangeDto[] = await invoke("startup_history", { limit: 50 });
      setStartupHistoryList(list);
    } catch (e) {
      setToastMsg(`⚠️ Lỗi đọc lịch sử: ${e}`);
    } finally {
      setHistoryLoading(false);
    }
  };

  const handleUndoStartupChange = async (changeId: string) => {
    setUndoingChange((prev) => ({ ...prev, [changeId]: true }));
    try {
      await invoke("startup_undo", { changeId });
      setToastMsg("✅ Đã hoàn tác thành công!");
      await handleLoadStartupHistory();
      await handleLoadStartupItems();
    } catch (e) {
      setToastMsg(`❌ Lỗi hoàn tác: ${e}`);
    } finally {
      setUndoingChange((prev) => ({ ...prev, [changeId]: false }));
    }
  };

  // 5. Quét Tàn dư ứng dụng mồ côi (Registry Uninstall Checker)
  const handleScanLeftovers = async () => {
    setLoading(true);
    setToastMsg("📦 Đang đối soát Registry Uninstall 64-bit/32-bit và rà soát thư mục mồ côi...");
    try {
      const items: LeftoverAppFolder[] = await invoke("scan_app_leftovers");
      setLeftovers(items);
      const allIds = new Set(items.map((i) => i.id));
      setSelectedLeftoverIds(allIds);
      const totalMb = items.reduce((acc, i) => acc + i.size_bytes, 0) / 1_048_576;
      setToastMsg(`✅ Phát hiện ${items.length} thư mục tàn dư mồ côi (${totalMb.toFixed(1)} MB).`);
    } catch (err) {
      setToastMsg(`⚠️ Lỗi quét tàn dư: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  // Thực thi dọn dẹp hàng loạt tàn dư ứng dụng vào Thùng rác
  const handleExecuteCleanSelectedLeftovers = async () => {
    if (selectedLeftoverIds.size === 0) {
      setToastMsg("⚠️ Vui lòng chọn ít nhất một thư mục tàn dư để dọn dẹp.");
      return;
    }
    setLoading(true);
    setToastMsg("🛡️ Đang thẩm định và đưa các thư mục tàn dư đã chọn vào Windows Recycle Bin...");
    try {
      const selectedItems = leftovers.filter((item) => selectedLeftoverIds.has(item.id));
      const pathsArray = Array.from(new Set(selectedItems.map((item) => item.path)));
      const report: CleanExecutionReport = await invoke("execute_clean_items", { paths: pathsArray });
      const freedMb = (report.total_freed_bytes / 1_048_576).toFixed(1);

      if (report.cleaned_count > 0) {
        let msg = `✅ Đã dọn dẹp thành công ${report.cleaned_count} thư mục tàn dư (${freedMb} MB).`;
        if (report.errors && report.errors.length > 0) {
          msg += ` (Bỏ qua ${report.errors.length} mục do quyền hệ thống/đang khóa)`;
        }
        setToastMsg(msg);
      } else if (report.errors && report.errors.length > 0) {
        setToastMsg(`⚠️ Không thể xóa: ${report.errors[0]}`);
      } else {
        setToastMsg("ℹ️ Không có thư mục tàn dư nào cần xóa.");
      }

      await refreshDrive();
      // Quét lại từ đĩa thực tế để danh sách đồng bộ 100% với tệp tin trên máy
      await handleScanLeftovers();
      setSelectedLeftoverIds(new Set());
    } catch (err) {
      setToastMsg(`❌ Lỗi dọn dẹp tàn dư: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  // 6. Tải lịch sử dọn dẹp kiểm toán (SQLite Audit Receipts)
  const handleLoadHistory = async () => {
    setLoading(true);
    try {
      const history: CleanupRecord[] = await invoke("get_cleanup_audit_history", { limit: 30 });
      setAuditHistory(history);
      await handleLoadVaultBatches();
      void invoke<SnapshotRecord[]>("get_snapshot_history", { drive: "C:\\" })
        .then(setSnapshots)
        .catch(() => {});
    } catch (err) {
      setToastMsg(`⚠️ Lỗi nạp lịch sử: ${err}`);
    } finally {
      setLoading(false);
    }
  };

  // Tải danh sách lô trong Kho cách ly ($MyOffice.Quarantine) trên TẤT CẢ các ổ đĩa
  const handleLoadVaultBatches = async () => {
    try {
      const batches: BatchInfoDto[] = await invoke("action_list_batches", { volume: null });
      setVaultBatches(batches);
      setSelectedVaultBatchIds(new Set());
    } catch (err) {
      console.error("Lỗi nạp danh sách kho:", err);
    }
  };

  const handleToggleExpandVaultBatch = async (batchId: string) => {
      if (expandedVaultBatchId === batchId) {
        setExpandedVaultBatchId(null);
        return;
      }
      setExpandedVaultBatchId(batchId);
      if (!vaultBatchItems[batchId]) {
        setLoadingVaultItems(true);
        try {
          const items = await invoke<VaultItemDto[]>("action_get_batch_items", { batchId });
          setVaultBatchItems((prev) => ({ ...prev, [batchId]: items }));
        } catch (err) {
          setToastMsg(`⚠️ Không đọc được chi tiết lô ${batchId}: ${err}`);
        } finally {
          setLoadingVaultItems(false);
        }
      }
    };

    const handleUndoBatch = async (batchId: string, itemSeqs: number[] | null = null) => {
      setLoading(true);
      try {
        const res: any = await invoke("action_undo", { batchId, itemSeqs });
        setToastMsg(`✅ Hoàn tác thành công! Đã khôi phục ${res.restored} mục (đổi tên ${res.renamed}).`);
        if (itemSeqs) {
          const items = await invoke<VaultItemDto[]>("action_get_batch_items", { batchId });
          setVaultBatchItems((prev) => ({ ...prev, [batchId]: items }));
        }
        await handleLoadVaultBatches();
      } catch (err) {
        setToastMsg(`⚠️ Lỗi hoàn tác: ${err}`);
      } finally {
        setLoading(false);
      }
    };

    const handleConfirmPurgeBatches = async () => {
      if (!confirmPurgeBatchIds || confirmPurgeBatchIds.length === 0) return;
      const targets = confirmPurgeBatchIds;
      setConfirmPurgeBatchIds(null);
      setLoading(true);
      let totalPurgedItems = 0;
      let totalFreedBytes = 0;
      const errors: string[] = [];
      try {
        for (const batchId of targets) {
          try {
            const res: any = await invoke("action_purge", { batchId, confirm: true });
            totalPurgedItems += res.purged_items ?? 0;
            totalFreedBytes += res.freed_bytes ?? 0;
          } catch (err) {
            errors.push(`${batchId}: ${err}`);
          }
        }
        if (errors.length > 0) {
          setToastMsg(`⚠️ Đã xóa ${totalPurgedItems} mục (${formatSize(totalFreedBytes)}), nhưng có ${errors.length} lỗi: ${errors[0]}`);
        } else {
          setToastMsg(`🗑️ Đã xóa vĩnh viễn ${targets.length} lô (${totalPurgedItems} mục). Giải phóng ${formatSize(totalFreedBytes)} dung lượng thực!`);
        }
        await handleLoadVaultBatches();
        refreshDrive();
      } finally {
        setLoading(false);
      }
    };

      // 7. Chụp snapshot đĩa cứng và nạp dòng thời gian
      const handleTakeSnapshot = async () => {
        setLoading(true);
        setToastMsg("📸 Đang lưu vết ảnh chụp dung lượng đĩa C:\\ vào SQLite WAL...");
        try {
          await invoke("save_drive_snapshot", { drive: "C:\\" });
          const list: SnapshotRecord[] = await invoke("get_snapshot_history", { drive: "C:\\" });
          setSnapshots(list);
          setToastMsg(`✅ Đã chụp snapshot thành công! Tổng cộng có ${list.length} mốc lịch sử.`);
        } catch (err) {
          setToastMsg(`⚠️ Lỗi chụp snapshot: ${err}`);
        } finally {
          setLoading(false);
        }
      };

      // 8. Kích hoạt bản quyền Ed25519
      const handleActivateLicense = async () => {
        if (!licenseInput.trim()) {
          setToastMsg("⚠️ Vui lòng dán nội dung chứng chỉ bản quyền .dtl");
          return;
        }
        setLoading(true);
        try {
          const updated: LicenseInfo = await invoke("activate_license", { licenseContent: licenseInput.trim() });
          setLicense(updated);
          setShowLicenseModal(false);
          setToastMsg(`🎉 Kích hoạt thành công! Gói: ${updated.license_type} (${updated.status})`);
        } catch (err) {
          setToastMsg(`❌ Lỗi kích hoạt: ${err}`);
        } finally {
          setLoading(false);
        }
      };

      // Tính % dung lượng đã dùng
      void [
        formatDurationSecondsHms,
        dupScanning,
        dupProgress,
        dupEstimate,
        dupSummary,
        dupGroups,
        groupMembers,
        loadingMembers,
        executingPlan,
        handleStartDupScan,
        handleCancelDupScan,
        handleContinueDupScan,
        handleSetKeep,
        handleMakePlan,
        handleExecuteDedupe,
        devcleanScanning,
        devcleanProgress,
        setDevcleanInactiveDays,
        setDevcleanIncludeActive,
        devcleanExecuting,
        setDevcleanVolume,
        selectByConfidence,
        handleDevcleanCancel,
        handleDevcleanExecute,
        handleExecuteCleanSelectedLeftovers,
      ];
      const usedGb = drive ? ((drive.total_mb - drive.free_mb) / 1024).toFixed(1) : "0";
      const totalGb = drive ? (drive.total_mb / 1024).toFixed(1) : "0";
      const freeGb = drive ? (drive.free_mb / 1024).toFixed(1) : "0";
      const usedPercent = drive && drive.total_mb > 0
        ? Math.round(((drive.total_mb - drive.free_mb) / drive.total_mb) * 100)
        : 0;

      return (
        <div style={{ display: "flex", flexDirection: "column", height: "100vh", backgroundColor: "var(--bg-app)" }}>
          {!isTauri() && (
            <div
              style={{
                background: "linear-gradient(90deg, #dc2626, #b91c1c)",
                color: "#ffffff",
                padding: "10px 20px",
                fontSize: "13px",
                fontWeight: 600,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                gap: "10px",
                borderBottom: "1px solid #7f1d1d",
                zIndex: 9999,
              }}
            >
              <span>⚠️ CHẾ ĐỘ TRÌNH DUYỆT (BROWSER MODE):</span>
              <span>
                Bạn đang mở ứng dụng trong trình duyệt Web. Để quét đĩa, dọn dẹp và sử dụng các tính năng hệ thống, bạn cần mở cửa sổ Desktop bằng lệnh:
                <code style={{ background: "rgba(0,0,0,0.3)", padding: "2px 6px", borderRadius: "4px", marginLeft: "6px" }}>
                  npm run tauri dev
                </code>
              </span>
            </div>
          )}
          {/* =========================================================================
          TOP NAVIGATION BAR (Fluent Shell: High-Level Tabs + Drive KPI + Ed25519 Badge)
          ========================================================================= */}
          <header
            style={{
              height: "52px",
              backgroundColor: "var(--bg-sidebar)",
              borderBottom: "1px solid var(--border-subtle)",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              padding: "0 18px",
              gap: "16px",
              zIndex: 10,
            }}
          >
            {/* Brand & Theme / Language Switcher */}
            <div style={{ display: "flex", alignItems: "center", gap: "20px" }}>
              <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                <div
                  style={{
                    width: "28px",
                    height: "28px",
                    borderRadius: "6px",
                    background: "linear-gradient(135deg, #10B981 0%, #3B82F6 100%)",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    fontWeight: 800,
                    fontSize: "14px",
                    color: "#fff",
                  }}
                >
                  O
                </div>
                <div>
                  <span style={{ fontWeight: 800, fontSize: "16px", letterSpacing: "0.2px" }}>Omniclean</span>
                  <button
                    onClick={() => setShowLicenseModal(true)}
                    style={{
                      marginLeft: "8px",
                      fontSize: "10px",
                      fontWeight: 700,
                      backgroundColor: license?.is_pro ? "rgba(234, 179, 8, 0.15)" : "var(--accent-subtle)",
                      color: license?.is_pro ? "#EAB308" : "var(--accent-primary)",
                      border: license?.is_pro ? "1px solid rgba(234, 179, 8, 0.3)" : "none",
                      padding: "2px 8px",
                      borderRadius: "4px",
                      cursor: "pointer",
                    }}
                  >
                    {license?.license_type === "PRO_LIFETIME"
                      ? `👑 PRO VĨNH VIỄN • ${license.customer_name || "Hoangbt"}`
                      : `👑 ${license?.license_type || "PRO"} (${license?.days_remaining ?? 30}d)`}
                  </button>
                </div>
              </div>

              {/* COLOR THEME SELECTOR (3 CHẾ ĐỘ MÀU) */}
              <div
                style={{
                  display: "flex",
                  backgroundColor: "rgba(0, 0, 0, 0.25)",
                  padding: "2px",
                  borderRadius: "6px",
                  border: "1px solid var(--border-subtle)",
                  gap: "2px",
                }}
              >
                {[
                  { id: "light", icon: "🌊", label: "Azure" },
                  { id: "midnight", icon: "🪻", label: "Lily" },
                  { id: "dark", icon: "🌙", label: "Tối" },
                ].map((th) => (
                  <button
                    key={th.id}
                    onClick={() => setTheme(th.id as any)}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: "4px",
                      padding: "4px 8px",
                      fontSize: "11px",
                      fontWeight: theme === th.id ? 700 : 500,
                      color: theme === th.id ? "#fff" : "var(--text-secondary)",
                      backgroundColor: theme === th.id ? "var(--accent-primary)" : "transparent",
                      border: "none",
                      borderRadius: "4px",
                      cursor: "pointer",
                    }}
                  >
                    <span>{th.icon}</span>
                    <span>{th.label}</span>
                  </button>
                ))}
              </div>

              {/* LANGUAGE SELECTOR (VIỆT / ANH) */}
              <div
                style={{
                  display: "flex",
                  backgroundColor: "rgba(0, 0, 0, 0.25)",
                  padding: "2px",
                  borderRadius: "6px",
                  border: "1px solid var(--border-subtle)",
                  gap: "2px",
                }}
              >
                {[
                  { id: "vi", label: "🇻🇳 Tiếng Việt" },
                  { id: "en", label: "🇬🇧 English" },
                ].map((l) => (
                  <button
                    key={l.id}
                    onClick={() => setLanguage(l.id as any)}
                    style={{
                      padding: "4px 8px",
                      fontSize: "11px",
                      fontWeight: lang === l.id ? 700 : 500,
                      color: lang === l.id ? "#fff" : "var(--text-secondary)",
                      backgroundColor: lang === l.id ? "var(--accent-primary)" : "transparent",
                      border: "none",
                      borderRadius: "4px",
                      cursor: "pointer",
                    }}
                  >
                    {l.label}
                  </button>
                ))}
              </div>
            </div>

            {/* Global Storage Quick Badge & Safety Shield Indicator */}
            <div style={{ display: "flex", alignItems: "center", gap: "16px" }}>
              {license && (
                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                  <button
                    onClick={async () => {
                      await navigator.clipboard.writeText(license.machine_id);
                      setToastMsg(`📋 Đã sao chép Mã máy: ${license.machine_id}`);
                    }}
                    style={{
                      fontFamily: "monospace",
                      fontSize: "11px",
                      color: "var(--text-muted)",
                      backgroundColor: "rgba(0, 0, 0, 0.2)",
                      padding: "4px 8px",
                      borderRadius: "4px",
                      border: "1px solid var(--border-subtle)",
                      cursor: "pointer",
                    }}
                    title="Bấm để sao chép Mã định danh phần cứng"
                  >
                    📋 ID: {license.machine_id}
                  </button>
                  <button
                    onClick={() => setActiveCleanerPage("settings")}
                    style={{
                      fontSize: "11px",
                      fontWeight: 700,
                      color: "#fff",
                      backgroundColor: "var(--accent-primary)",
                      padding: "4px 10px",
                      borderRadius: "4px",
                      border: "none",
                      cursor: "pointer",
                    }}
                    title="Đăng ký tài khoản Miễn phí (CRM) hoặc Kích hoạt PRO qua Email"
                  >
                    {license?.customer_email ? `👤 ${license.customer_email}` : "✨ Đăng ký / Đăng nhập"}
                  </button>
                </div>
              )}

              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: "8px",
                  backgroundColor: "var(--bg-surface)",
                  padding: "4px 12px",
                  borderRadius: "6px",
                  border: "1px solid var(--border-default)",
                  fontSize: "12px",
                }}
              >
                <span style={{ color: "var(--success)" }}>🛡️ Safety Shield</span>
                <span style={{ color: "var(--text-muted)" }}>|</span>
                <span style={{ color: "var(--text-secondary)" }}>
                  Ổ C: Đã dùng {usedGb} GB / {totalGb} GB ({freeGb} GB trống)
                </span>
                <div
                  style={{
                    width: "60px",
                    height: "6px",
                    backgroundColor: "var(--border-default)",
                    borderRadius: "3px",
                    overflow: "hidden",
                    marginLeft: "4px",
                  }}
                >
                  <div
                    style={{
                      width: `${usedPercent}%`,
                      height: "100%",
                      backgroundColor: usedPercent > 85 ? "var(--danger)" : "var(--accent-primary)",
                    }}
                  />
                </div>
              </div>
            </div>
          </header>

          {!isTauri() && (
            <div
              style={{
                backgroundColor: "#dc2626",
                color: "#ffffff",
                padding: "10px 16px",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                fontWeight: 600,
                fontSize: "13px",
                zIndex: 9999,
              }}
            >
              <span>
                ⚠️ <strong>CẢNH BÁO MÔI TRƯỜNG WEB:</strong> Bạn đang mở MyOffice trong trình duyệt Web thông thường (không có Native Tauri IPC). Các tính năng quét đĩa, MFT, và dọn dẹp hệ thống chỉ hoạt động trong ứng dụng Desktop native!
              </span>
              <span style={{ fontSize: "12px", opacity: 0.9 }}>
                Chạy lệnh: <code style={{ backgroundColor: "rgba(0,0,0,0.3)", padding: "2px 6px", borderRadius: "4px" }}>npm run tauri dev</code> trong terminal
              </span>
            </div>
          )}

{/* =========================================================================
          BODY: SIDEBAR + CONTENT VIEW
          ========================================================================= */}
      <div style={{ display: "flex", flex: 1, overflow: "hidden" }}>
        {/* SIDEBAR NAVIGATION */}
        <aside
          style={{
            width: "264px",
            minWidth: "264px",
            backgroundColor: "var(--bg-sidebar)",
            borderRight: "1px solid var(--border-subtle)",
            display: "flex",
            flexDirection: "column",
            justifyContent: "space-between",
            padding: "14px 8px",
          }}
        >
          {/* Menu items theo 5 Nhóm Chức Năng Cấp Cao */}
          <nav style={{ display: "flex", flexDirection: "column", gap: "10px", overflowY: "auto", flex: 1, paddingRight: "2px" }}>
            {[
              {
                category: t("nav_cat_overview"),
                items: [
                  { id: "dashboard", icon: "📊", label: t("nav_dashboard"), badge: "", safety: "🟢" },
                  { id: "disk_tree", icon: "🌳", label: t("nav_treemap"), badge: "", safety: "🟢" },
                ],
              },
              {
                category: t("nav_cat_cleanup"),
                items: [
                  { id: "smart_clean", icon: "⚡", label: t("nav_smart_clean"), badge: "", safety: "🟢" },
                  { id: "apps", icon: "📦", label: t("nav_uninstaller"), badge: "", safety: "🟡" },
                  { id: "startup", icon: "🚀", label: t("nav_startup"), badge: "", safety: "🔴" },
                ],
              },
              {
                category: t("nav_cat_dev"),
                items: [
                  { id: "orphan", icon: "🤖", label: t("nav_orphan"), badge: t("badge_pro"), safety: "🟡" },
                  { id: "dev_clean", icon: "💻", label: t("nav_dev_clean"), badge: t("badge_pro"), safety: "🟡" },
                  { id: "wsl", icon: "🐧", label: t("nav_wsl"), badge: t("badge_pro"), safety: "🔴" },
                ],
              },
              {
                category: t("nav_cat_files"),
                items: [
                  { id: "duplicates", icon: "🧬", label: t("nav_duplicates"), badge: t("badge_pro"), safety: "🟡" },
                ],
              },
              {
                category: t("nav_cat_system"),
                items: [
                  { id: "history", icon: "🔄", label: t("nav_history"), badge: "", safety: "🟢" },
                  { id: "settings", icon: "🛡️", label: t("nav_settings"), badge: "", safety: "🟢" },
                ],
              },
            ].map((group) => (
              <div key={group.category} style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                <div style={{ padding: "4px 8px", fontSize: "10px", fontWeight: 700, color: "var(--text-muted)", letterSpacing: "0.5px" }}>
                  {group.category}
                </div>
                {group.items.map((item) => (
                  <button
                    key={item.id}
                    onClick={() => {
                      setActiveCleanerPage(item.id as any);
                      if (item.id === "history") handleLoadHistory();
                      if (item.id === "apps") {
                        if (uninstallV2) void loadInstalledApps();
                        else handleScanLeftovers();
                      }
                      if (item.id === "wsl") handleLoadWslDistros();
                      if (item.id === "startup") handleLoadStartupItems();
                    }}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      padding: "6px 10px",
                      fontSize: "12px",
                      color: activeCleanerPage === item.id ? "var(--text-primary)" : "var(--text-secondary)",
                      backgroundColor: activeCleanerPage === item.id ? "var(--bg-surface-active)" : "transparent",
                      border: "none",
                      borderRadius: "6px",
                      cursor: "pointer",
                      textAlign: "left",
                      fontWeight: activeCleanerPage === item.id ? 700 : 400,
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "6px", overflow: "hidden", minWidth: 0, flex: 1 }}>
                      <span style={{ fontSize: "14px", flexShrink: 0 }}>{item.icon}</span>
                      <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{item.label}</span>
                      {item.badge && (
                        <span
                          style={{
                            fontSize: "9px",
                            padding: "1px 5px",
                            borderRadius: "4px",
                            backgroundColor: "rgba(234, 179, 8, 0.18)",
                            color: "#D97706",
                            fontWeight: 700,
                            flexShrink: 0,
                          }}
                        >
                          {item.badge}
                        </span>
                      )}
                    </div>
                    <span style={{ fontSize: "9px", flexShrink: 0, marginLeft: "6px" }}>{item.safety}</span>
                  </button>
                ))}
              </div>
            ))}
          </nav>

          {/* Footer Sidebar Info */}
          <div
            style={{
              padding: "10px",
              backgroundColor: "rgba(0,0,0,0.06)",
              borderRadius: "8px",
              fontSize: "11px",
              color: "var(--text-muted)",
              lineHeight: 1.5,
              marginTop: "8px",
            }}
          >
            <div>⚡ <strong>Omniclean Pure Native</strong></div>
            <div>Tauri v2 + 100% Rust Core</div>
            <div style={{ color: "var(--success)", marginTop: "2px" }}>● Zero Python Overhead</div>
          </div>
        </aside>

        {/* MAIN CONTENT VIEW AREA */}
        <main
          style={{
            flex: 1,
            display: "flex",
            flexDirection: "column",
            overflow: "hidden",
            backgroundColor: "var(--bg-app)",
          }}
        >
          <div
            style={{
              padding: "16px 24px",
              borderBottom: "1px solid var(--border-subtle)",
              backgroundColor: "var(--bg-surface)",
              display: "flex",
              justifyContent: "space-between",
              alignItems: "center",
              gap: "12px",
            }}
          >
            <div>
              <h2 style={{ fontSize: "16px", fontWeight: 700, margin: 0 }}>
                {activeCleanerPage === "dashboard"
                  ? "Trung Tâm Điều Hành Hệ Thống"
                  : activeCleanerPage === "disk_tree"
                  ? "Cây Phân Bổ Dung Lượng & Chỉ Mục MFT"
                  : activeCleanerPage === "smart_clean"
                  ? "Dọn Dẹp Hệ Thống Thông Minh (283 Luật)"
                  : activeCleanerPage === "apps"
                  ? "Gỡ Cài Đặt Sâu & Tàn Dư Ứng Dụng"
                  : activeCleanerPage === "startup"
                  ? "Ứng Dụng Khởi Động & Dịch Vụ"
                  : activeCleanerPage === "orphan"
                  ? "Dọn Tệp Dư Thừa Cũ"
                  : activeCleanerPage === "dev_clean"
                  ? "Dọn Dự Án Lập Trình (S06)"
                  : activeCleanerPage === "wsl"
                  ? "Thu Gọn Đĩa Ảo WSL2 (S07)"
                  : activeCleanerPage === "duplicates"
                  ? "Dò Tìm Tệp & Thư Mục Trùng Lặp (Blake3)"
                  : activeCleanerPage === "history"
                  ? "Trung Tâm Lịch Sử & Kho Cách Ly Hoàn Tác"
                  : "Cài Đặt & Bản Quyền"}
              </h2>
            </div>
            <div>
              {activeCleanerPage === "disk_tree" ? (
                <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
                  <select
                    value={treeVolume}
                    onChange={(e) => setTreeVolume(e.target.value)}
                    style={{
                      padding: "7px 10px",
                      fontSize: "12.5px",
                      borderRadius: "6px",
                      border: "1px solid var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                    }}
                  >
                    {dupxVolumes.map((v) => (
                      <option key={v.volume_key} value={v.volume_key}>{v.volume_key}</option>
                    ))}
                  </select>
                  <button
                    onClick={handleIndexRefresh}
                    disabled={indexScanning || loading}
                    style={{
                      padding: "8px 16px",
                      fontSize: "13px",
                      fontWeight: 600,
                      backgroundColor: "var(--accent-primary)",
                      color: "#fff",
                      border: "none",
                      borderRadius: "6px",
                      cursor: "pointer",
                    }}
                  >
                    {indexScanning ? "⏳ Đang quét..." : `⚡ Quét Cây Thư Mục ${treeVolume}\\`}
                  </button>
                  {indexScanning && (
                    <button
                      onClick={handleCancelIndexScan}
                      style={{
                        padding: "8px 14px",
                        fontSize: "13px",
                        fontWeight: 600,
                        backgroundColor: "rgba(239, 68, 68, 0.15)",
                        color: "var(--danger)",
                        border: "1px solid var(--danger)",
                        borderRadius: "6px",
                        cursor: "pointer",
                      }}
                    >
                      Hủy quét
                    </button>
                  )}
                  <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>Helper: {helperState}</span>
                </div>
              ) : activeCleanerPage === "smart_clean" ? (
                <button
                  onClick={handleSmartScan}
                  disabled={loading}
                  style={{
                    padding: "8px 18px",
                    fontSize: "13px",
                    fontWeight: 600,
                    backgroundColor: "var(--accent-primary)",
                    color: "#fff",
                    border: "none",
                    borderRadius: "6px",
                    cursor: "pointer",
                  }}
                >
                  {loading ? "⏳ Đang quét..." : "⚡ Quét Toàn Diện"}
                </button>
              ) : activeCleanerPage === "duplicates" ? (
                <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
                  <button
                    onClick={handleStartDupxScan}
                    disabled={dupxScanning || loading || selectedVolumes.length === 0}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: "8px",
                      padding: "8px 18px",
                      fontSize: "13px",
                      fontWeight: 600,
                      backgroundColor: dupxScanning ? "var(--border-default)" : "var(--accent-primary)",
                      color: "#fff",
                      border: "none",
                      borderRadius: "6px",
                      cursor: dupxScanning || selectedVolumes.length === 0 ? "not-allowed" : "pointer",
                    }}
                  >
                    <span>{dupxScanning ? "⏳" : "👯"}</span>
                    <span>{dupxScanning ? "Đang quét..." : `Quét Trùng ${selectedVolumes.length} Ổ [${selectedVolumes.join(", ")}]`}</span>
                  </button>
                  {dupxScanning && (
                    <button
                      onClick={handleCancelDupxScan}
                      style={{
                        padding: "8px 14px",
                        fontSize: "13px",
                        fontWeight: 600,
                        backgroundColor: "rgba(239, 68, 68, 0.15)",
                        color: "var(--danger)",
                        border: "1px solid var(--danger)",
                        borderRadius: "6px",
                        cursor: "pointer",
                      }}
                    >
                      Hủy quét
                    </button>
                  )}
                  {dupxSummary && dupxSummary.state === "complete" && (
                    <button
                      onClick={() => void handleDupxMakePlans(Array.from(selectedDupxFileGroupIds))}
                      disabled={selectedDupxFileGroupIds.size === 0 || makingDupxPlans}
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: "6px",
                        padding: "8px 14px",
                        fontSize: "13px",
                        fontWeight: 600,
                        backgroundColor: selectedDupxFileGroupIds.size === 0 || makingDupxPlans ? "var(--border-default)" : "#10b981",
                        color: "#fff",
                        border: "none",
                        borderRadius: "6px",
                        cursor: selectedDupxFileGroupIds.size === 0 || makingDupxPlans ? "not-allowed" : "pointer",
                      }}
                    >
                      <span>{makingDupxPlans ? "⏳" : "🗑️"}</span>
                      <span>{makingDupxPlans ? "Đang lập kế hoạch..." : `Xóa Tệp Đã Chọn (${selectedDupxFileGroupIds.size} nhóm)`}</span>
                    </button>
                  )}
                </div>
              ) : activeCleanerPage === "dev_clean" ? (
          <button
            onClick={handleScanDev}
            disabled={loading}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "8px 18px",
              fontSize: "13px",
              fontWeight: 600,
              backgroundColor: loading ? "var(--border-default)" : "var(--accent-primary)",
              color: "#fff",
              border: "none",
              borderRadius: "6px",
              cursor: loading ? "not-allowed" : "pointer",
            }}
          >
            <span>{loading ? "⏳" : "💻"}</span>
            <span>{loading ? "Đang dò dự án..." : "Quét Dự Án D:\\SEMAS"}</span>
          </button>
        ) : activeCleanerPage === "apps" ? (
          <button
            onClick={() => (uninstallV2 ? void loadInstalledApps() : handleScanLeftovers())}
            disabled={uninstallV2 ? loadingApps : loading}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "8px 18px",
              fontSize: "13px",
              fontWeight: 600,
              backgroundColor: (uninstallV2 ? loadingApps : loading) ? "var(--border-default)" : "var(--accent-primary)",
              color: "#fff",
              border: "none",
              borderRadius: "6px",
              cursor: (uninstallV2 ? loadingApps : loading) ? "not-allowed" : "pointer",
            }}
          >
            <span>{uninstallV2 ? (loadingApps ? "⏳" : "🔄") : "📦"}</span>
            <span>{uninstallV2 ? (loadingApps ? "Đang tải..." : "Làm Mới Ứng Dụng") : "Quét Tàn Dư Mồ Côi"}</span>
          </button>
        ) : activeCleanerPage === "wsl" ? (
          <button
            onClick={handleLoadWslDistros}
            disabled={wslLoading || wslCompacting}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "8px 18px",
              fontSize: "13px",
              fontWeight: 600,
              backgroundColor: wslLoading || wslCompacting ? "var(--border-default)" : "var(--accent-primary)",
              color: "#fff",
              border: "none",
              borderRadius: "6px",
              cursor: wslLoading || wslCompacting ? "not-allowed" : "pointer",
            }}
          >
            <span>{wslLoading ? "⏳" : "🔄"}</span>
            <span>{wslLoading ? "Đang tải..." : "Làm Mới Danh Sách WSL"}</span>
          </button>
        ) : activeCleanerPage === "startup" ? (
          <button
            onClick={() => {
              if (startupSubTab === "startup") handleLoadStartupItems();
              else if (startupSubTab === "services") handleLoadServices();
              else if (startupSubTab === "tasks") handleLoadTasks();
              else if (startupSubTab === "history") handleLoadStartupHistory();
            }}
            disabled={startupLoading || servicesLoading || tasksLoading || historyLoading}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "8px 18px",
              fontSize: "13px",
              fontWeight: 600,
              backgroundColor: "var(--accent-primary)",
              color: "#fff",
              border: "none",
              borderRadius: "6px",
              cursor: "pointer",
            }}
          >
            <span>🔄</span>
            <span>Làm Mới</span>
          </button>
        ) : activeCleanerPage === "dashboard" || activeCleanerPage === "orphan" ? (
          null
        ) : (
          <button
            onClick={handleSmartScan}
            disabled={loading}
            style={{
              display: "flex",
              alignItems: "center",
              gap: "8px",
              padding: "8px 18px",
              fontSize: "13px",
              fontWeight: 600,
              backgroundColor: loading ? "var(--border-default)" : "var(--accent-primary)",
              color: "#fff",
              border: "none",
              borderRadius: "6px",
              cursor: loading ? "not-allowed" : "pointer",
              boxShadow: "0 2px 8px rgba(29, 114, 254, 0.3)",
            }}
          >
            <span>{loading ? "⏳" : "⚡"}</span>
            <span>{loading ? "Đang quét đa luồng..." : "Quét Toàn Diện"}</span>
          </button>
        )}
      </div>
    </div>

    {/* Toast Notification Banner */}
    {toastMsg && (
      <div
        style={{
          backgroundColor: "var(--bg-surface)",
          borderBottom: "1px solid var(--border-default)",
          padding: "8px 24px",
          fontSize: "12px",
          color: "var(--text-primary)",
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
        }}
      >
        <span>{toastMsg}</span>
        <button
          onClick={() => setToastMsg("")}
          style={{ background: "none", border: "none", color: "var(--text-muted)", cursor: "pointer" }}
        >
          ✕
        </button>
      </div>
    )}

    {/* Vùng nội dung tương ứng */}
    <div style={{ flex: 1, overflowY: "auto", padding: "24px" }}>
      {activeCleanerPage === "dashboard" ? (
        <DashboardView
          onNavigate={(page) => setActiveCleanerPage(page as any)}
          onRunQuickClean={handleSmartScan}
        />
      ) : activeCleanerPage === "orphan" ? (
        <OrphanView />
      ) : activeCleanerPage === "dev_clean" ? (
        <DevCleanView
          volumes={dupxVolumes}
          selectedVolume={devcleanVolume}
          onSelectVolume={setDevcleanVolume}
          inactiveDays={devcleanInactiveDays}
          onChangeInactiveDays={setDevcleanInactiveDays}
          includeActive={devcleanIncludeActive}
          onToggleIncludeActive={setDevcleanIncludeActive}
          scanning={devcleanScanning}
          executing={devcleanExecuting}
          progress={devcleanProgress}
          projects={devcleanProjectsList}
          selection={devcleanSelection}
          onToggleSelection={(key) =>
            setDevcleanSelection((prev) => ({ ...prev, [key]: !prev[key] }))
          }
          onSelectPreset={(mode) => selectByConfidence(mode)}
          onScan={handleDevcleanScan}
          onCancel={handleDevcleanCancel}
          onExecute={handleDevcleanExecute}
        />
      ) : activeCleanerPage === "disk_tree" ? (
        /* DISK TREE & TREEMAP VIEW */
        <div style={{ display: "flex", flexDirection: "column", height: "100%", minHeight: "500px", gap: "8px" }}>
          {indexEnabled && (indexScanning || indexStatus) && (
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                padding: "8px 12px",
                backgroundColor: "var(--bg-surface)",
                borderRadius: "6px",
                border: "1px solid var(--border-subtle)",
                fontSize: "12px",
                color: "var(--text-secondary)",
              }}
            >
              <span>
                {indexScanning && indexProgress
                  ? `Đang lập chỉ mục ${indexProgress.volume}\\ — ${indexProgress.files.toLocaleString()} tệp · ${indexProgress.dirs.toLocaleString()} thư mục · ${formatSize(indexProgress.bytes)} (${formatDurationHms(indexProgress.elapsed_ms)})`
                  : indexScanning
                    ? `Đang khởi tạo quét index ${treeVolume}\\...`
                    : indexStatus?.scan_state === "complete"
                      ? `Index SQLite ${treeVolume}\\ sẵn sàng — ${indexStatus.files.toLocaleString()} tệp · ${indexStatus.dirs.toLocaleString()} thư mục · ${(indexStatus.bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
                      : `Trạng thái index ${treeVolume}\\: ${indexStatus?.scan_state ?? "none"}`}
              </span>
              <span style={{ color: "var(--text-muted)" }}>Chế độ: SQLite Index (top 300/cấp)</span>
            </div>
          )}
          {treeData ? (
            <TreemapCanvas
              data={treeData}
              onDrillDown={indexEnabled ? handleTreemapDrillDown : undefined}
            />
          ) : (
            <div
              style={{
                padding: "60px",
                textAlign: "center",
                backgroundColor: "var(--bg-surface)",
                borderRadius: "12px",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div style={{ fontSize: "40px", marginBottom: "16px" }}>🌳</div>
              <h3 style={{ fontSize: "16px", marginBottom: "8px" }}>Bản Đồ Khối Dung Lượng Treemap Canvas 60 FPS</h3>
              <p style={{ fontSize: "13px", color: "var(--text-secondary)", maxWidth: "500px", margin: "0 auto 20px auto" }}>
                Chọn ổ đĩa và bấm nút <strong>{`"Quét Cây Thư Mục ${treeVolume}\\"`}</strong> ở góc trên bên phải để bắt đầu quét cây thư mục đa luồng với Rayon / SQLite Index và dựng biểu đồ trực quan.
              </p>
              <button
                onClick={handleScanTree}
                disabled={loading}
                style={{
                  padding: "10px 24px",
                  fontSize: "14px",
                  fontWeight: 600,
                  backgroundColor: "var(--accent-primary)",
                  color: "#fff",
                  border: "none",
                  borderRadius: "6px",
                  cursor: "pointer",
                }}
              >
                Bắt Đầu Quét Ngay
              </button>
            </div>
          )}
        </div>
      ) : activeCleanerPage === "duplicates" ? (
        /* DUPLICATES VIEW (S05b CROSS-VOLUME V2 & S05 SINGLE-VOLUME) */
        <div style={{ display: "flex", flexDirection: "column", gap: "16px", height: "100%" }}>
          {/* Segmented Mode Switcher */}
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <div style={{ display: "flex", gap: "6px", backgroundColor: "var(--bg-surface)", padding: "4px", borderRadius: "8px", border: "1px solid var(--border-subtle)" }}>
              <button
                onClick={() => setDedupeCrossV2(true)}
                style={{
                  padding: "6px 14px",
                  fontSize: "12px",
                  fontWeight: dedupeCrossV2 ? 700 : 500,
                  backgroundColor: dedupeCrossV2 ? "var(--accent-primary)" : "transparent",
                  color: dedupeCrossV2 ? "#fff" : "var(--text-secondary)",
                  border: "none",
                  borderRadius: "6px",
                  cursor: "pointer",
                }}
              >
                ⚡ Quét Nhiều Ổ Đĩa
              </button>
              <button
                onClick={() => setDedupeCrossV2(false)}
                style={{
                  padding: "6px 14px",
                  fontSize: "12px",
                  fontWeight: !dedupeCrossV2 ? 700 : 500,
                  backgroundColor: !dedupeCrossV2 ? "var(--accent-primary)" : "transparent",
                  color: !dedupeCrossV2 ? "#fff" : "var(--text-secondary)",
                  border: "none",
                  borderRadius: "6px",
                  cursor: "pointer",
                }}
              >
                Chỉ Quét Ổ C:\
              </button>
            </div>

            {dedupeCrossV2 && (
              <span style={{ fontSize: "12px", color: "var(--text-muted)" }}>
                So sánh từng byte (thuật toán BLAKE3) · An toàn qua Kho Cách Ly
              </span>
            )}
          </div>

          {dedupeCrossV2 ? (
                  /* S05b: CROSS-VOLUME DEDUPLICATION V2 VIEW */
                  <>
              {/* Thẻ Chọn Ổ Đĩa & Cấu Hình Ưu Tiên */}
              <div
                style={{
                  padding: "16px 20px",
                  backgroundColor: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                  borderRadius: "10px",
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "12px" }}>
                  <div>
                    <div style={{ fontWeight: 700, fontSize: "14px" }}>🗄️ Chọn Ổ Đĩa Quét Tệp Trùng</div>
                    <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                      Chọn các ổ đĩa cần đối soát. Hệ thống tự động kiểm tra chữ ký ổ đĩa và bảo vệ bản gốc trước khi dọn.
                    </div>
                  </div>
                  <button
                    onClick={loadDupxVolumes}
                    style={{
                      padding: "4px 10px",
                      fontSize: "11px",
                      backgroundColor: "transparent",
                      border: "1px solid var(--border-subtle)",
                      borderRadius: "4px",
                      cursor: "pointer",
                      color: "var(--text-secondary)",
                    }}
                  >
                    🔄 Làm mới ổ đĩa
                  </button>
                </div>

                {/* Danh sách ổ đĩa */}
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))", gap: "10px", marginBottom: "14px" }}>
                  {dupxVolumes.map((v) => {
                    const isSelected = selectedVolumes.includes(v.volume_key);
                    const isRemote = v.drive_kind === "remote";
                    const isRemovable = v.drive_kind === "removable";
                    const freeGb = (v.free_bytes / (1024 * 1024 * 1024)).toFixed(1);
                    const totalGb = (v.total_bytes / (1024 * 1024 * 1024)).toFixed(1);

                    return (
                      <div
                        key={v.volume_key}
                        onClick={() => {
                          if (isRemote) {
                            setToastMsg("⚠️ Ổ mạng không được hỗ trợ quét tệp trùng (E-DUPX-001).");
                            return;
                          }
                          if (!v.has_complete_index) {
                            setToastMsg(`⚠️ Ổ ${v.volume_key} chưa được tạo chỉ mục dữ liệu (E-DUPX-003). Bạn có thể bấm nút [⚡ Tạo index cho ${v.volume_key}] ngay dưới hoặc tại tab "Cây dung lượng & Treemap".`);
                            return;
                          }
                          if (isRemovable && !includeRemovable) {
                            setToastMsg("⚠️ Vui lòng bật 'Quét cả ổ rời USB' để chọn ổ này.");
                            return;
                          }
                          setSelectedVolumes((prev) =>
                            prev.includes(v.volume_key)
                              ? prev.filter((k) => k !== v.volume_key)
                              : [...prev, v.volume_key]
                          );
                        }}
                        style={{
                          padding: "10px 12px",
                          borderRadius: "8px",
                          border: `1px solid ${isSelected ? "var(--accent-primary)" : "var(--border-subtle)"}`,
                          backgroundColor: isSelected ? "rgba(99, 102, 241, 0.08)" : "var(--bg-app)",
                          cursor: isRemote || !v.has_complete_index ? "not-allowed" : "pointer",
                          opacity: isRemote || !v.has_complete_index ? 0.65 : 1,
                          transition: "all 0.15s ease",
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "4px" }}>
                          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                            <input
                              type="checkbox"
                              checked={isSelected}
                              disabled={isRemote}
                              readOnly
                              style={{ cursor: isRemote ? "not-allowed" : "pointer" }}
                            />
                            <span style={{ fontWeight: 700, fontSize: "14px" }}>{v.volume_key}</span>
                            <span style={{ fontSize: "12px", color: "var(--text-secondary)" }}>{v.label || "No label"}</span>
                          </div>
                          <span
                            style={{
                              fontSize: "10px",
                              padding: "2px 6px",
                              borderRadius: "4px",
                              backgroundColor: isRemote ? "#475569" : isRemovable ? "#f59e0b" : "#10b981",
                              color: "#fff",
                              fontWeight: 600,
                            }}
                          >
                            {isRemote ? "Mạng (Cấm)" : isRemovable ? "USB" : "Cố định"}
                          </span>
                        </div>

                        <div style={{ fontSize: "11px", color: "var(--text-muted)", display: "flex", justifyContent: "space-between" }}>
                          <span>FS: {v.file_system} ({v.serial})</span>
                          <span>Trống: {freeGb} / {totalGb} GB</span>
                        </div>

                        <div style={{ marginTop: "6px", paddingTop: "6px", borderTop: "1px dashed var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "4px" }}>
                          <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
                            <span style={{ color: v.has_complete_index ? "#10b981" : "#f59e0b", fontWeight: 600, fontSize: "11px" }}>
                              {v.has_complete_index ? "✓ Đã lập chỉ mục" : "⚠️ Cần lập chỉ mục trước"}
                            </span>
                            {preferVolume === v.volume_key && (
                              <span style={{ color: "var(--accent-primary)", fontWeight: 700, fontSize: "11px" }}>★ Ưu tiên</span>
                            )}
                          </div>
                          {!v.has_complete_index && !isRemote && (
                            <button
                              onClick={(e) => {
                                e.stopPropagation();
                                void handleIndexVolume(v.volume_key);
                              }}
                              disabled={indexingVolume !== null}
                              style={{
                                padding: "3px 8px",
                                fontSize: "10.5px",
                                fontWeight: 600,
                                borderRadius: "4px",
                                border: "1px solid var(--accent-primary)",
                                backgroundColor: "transparent",
                                color: "var(--accent-primary)",
                                cursor: indexingVolume !== null ? "not-allowed" : "pointer",
                              }}
                            >
                              {indexingVolume === v.volume_key ? "⏳ Đang tạo..." : "⚡ Tạo index"}
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>

                {/* Cấu hình nơi ưu tiên giữ bản & USB */}
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "12px" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                    <span style={{ fontSize: "12px", color: "var(--text-secondary)", fontWeight: 600 }}>Nơi ưu tiên giữ bản:</span>
                    <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
                      <button
                        onClick={() => handleDupxSetPrefer("")}
                        style={{
                          padding: "4px 10px",
                          fontSize: "11px",
                          borderRadius: "4px",
                          border: "1px solid var(--border-subtle)",
                          backgroundColor: preferVolume === "" ? "var(--accent-primary)" : "transparent",
                          color: preferVolume === "" ? "#fff" : "var(--text-secondary)",
                          cursor: "pointer",
                        }}
                      >
                        Tự động (Mỗi ổ 1 bản)
                      </button>
                      {selectedVolumes.map((vol) => (
                        <button
                          key={vol}
                          onClick={() => handleDupxSetPrefer(vol)}
                          style={{
                            padding: "4px 10px",
                            fontSize: "11px",
                            borderRadius: "4px",
                            border: "1px solid var(--border-subtle)",
                            backgroundColor: preferVolume === vol ? "var(--accent-primary)" : "transparent",
                            color: preferVolume === vol ? "#fff" : "var(--text-secondary)",
                            cursor: "pointer",
                          }}
                        >
                          Ưu tiên {vol}
                        </button>
                      ))}
                    </div>
                  </div>

                  <label style={{ display: "flex", alignItems: "center", gap: "6px", fontSize: "12px", cursor: "pointer" }}>
                    <input
                      type="checkbox"
                      checked={includeRemovable}
                      onChange={(e) => setIncludeRemovable(e.target.checked)}
                    />
                    <span>Quét cả ổ rời USB</span>
                  </label>
                </div>
              </div>

              {/* Thanh Tiến Độ Khi Đang Quét Xuyên Ổ */}
              {dupxScanning && dupxProgress && (
                <div
                  style={{
                    padding: "14px 20px",
                    backgroundColor: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    borderRadius: "8px",
                  }}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", fontSize: "12px", marginBottom: "8px" }}>
                    <span>
                      Giai đoạn: <strong>
                        {dupxProgress.phase === "tier0"
                          ? "Tầng 0: Sàng lọc kích thước xuyên ổ (SQL)"
                          : dupxProgress.phase === "tier1"
                            ? `Tầng 1: Băm 3 mẫu 16 KiB với xxh3 (${dupxProgress.volume})`
                            : dupxProgress.phase === "tier2"
                              ? `Tầng 2: Băm mật mã BLAKE3 toàn tệp (${dupxProgress.volume})`
                              : dupxProgress.phase === "rules"
                                ? "Áp dụng 7 quy tắc giữ bản tất định"
                                : "Hoàn tất"}
                      </strong>
                    </span>
                    <span>
                      {dupxProgress.files_done.toLocaleString()} / {dupxProgress.files_total.toLocaleString()} tệp · {formatSize(dupxProgress.bytes_done)} ({formatDurationHms(dupxProgress.elapsed_ms)})
                    </span>
                  </div>
                  <div style={{ height: "6px", backgroundColor: "var(--bg-app)", borderRadius: "3px", overflow: "hidden" }}>
                    <div
                      style={{
                        height: "100%",
                        width: `${dupxProgress.files_total > 0 ? (dupxProgress.files_done / dupxProgress.files_total) * 100 : 0}%`,
                        backgroundColor: "var(--accent-primary)",
                        transition: "width 0.2s ease",
                      }}
                    />
                  </div>
                </div>
              )}

              {/* Summary Card nếu đã có kết quả quét nhiều ổ */}
              {dupxSummary && dupxSummary.state === "complete" && (
                <div
                  style={{
                    padding: "16px 20px",
                    backgroundColor: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    borderRadius: "8px",
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                  }}
                >
                  <div style={{ display: "flex", gap: "24px", alignItems: "center" }}>
                    <div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>NHÓM TRÙNG XUYÊN Ổ</div>
                      <div style={{ fontSize: "20px", fontWeight: 700, color: "var(--accent-primary)" }}>
                        {dupxSummary.groups_found.toLocaleString()}
                      </div>
                    </div>
                    <div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>DUNG LƯỢNG THU HỒI</div>
                      <div style={{ fontSize: "20px", fontWeight: 700, color: "#10b981" }}>
                        {fmtSize(dupxSummary.reclaimable_bytes)}
                      </div>
                    </div>
                    <div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>CÁC Ổ ĐÃ DÒ QUÉT</div>
                      <div style={{ fontSize: "13px", fontWeight: 600, color: "var(--text-primary)", marginTop: "4px" }}>
                        {dupxSummary.volumes_scanned.join(", ")}
                      </div>
                    </div>
                    {dupxSummary.needs_choice_groups > 0 && (
                      <div style={{ padding: "6px 12px", backgroundColor: "rgba(245, 158, 11, 0.15)", borderRadius: "6px", border: "1px solid #f59e0b" }}>
                        <div style={{ fontSize: "12px", fontWeight: 700, color: "#f59e0b" }}>
                          ⚠️ {dupxSummary.needs_choice_groups} nhóm cần chọn nơi giữ (bản duy nhất trên USB)
                        </div>
                      </div>
                    )}
                  </div>
                  <button
                    onClick={() => void handleDupxMakePlans()}
                    disabled={dupxGroups.length === 0 || makingDupxPlans}
                    style={{
                      padding: "10px 20px",
                      fontSize: "13px",
                      fontWeight: 600,
                      backgroundColor: makingDupxPlans ? "var(--border-default)" : "#10b981",
                      color: "#fff",
                      border: "none",
                      borderRadius: "6px",
                      cursor: dupxGroups.length === 0 || makingDupxPlans ? "not-allowed" : "pointer",
                    }}
                  >
                    {makingDupxPlans ? "⏳ Đang lập kế hoạch..." : "🗑️ Xem & Xóa Tất Cả Bản Thừa"}
                  </button>
                </div>
              )}

              {/* Thanh Chuyển Quy Trình 2 Bước: Dọn Thư Mục Trước -> Dọn File Sau */}
              {dupxGroups.length > 0 && (
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    padding: "8px 12px",
                    backgroundColor: "var(--bg-surface)",
                    borderRadius: "8px",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div style={{ display: "flex", gap: "8px" }}>
                    <button
                      onClick={() => {
                        setDupxViewMode("folders");
                        if (dupxRunId && dupxFolders.length === 0 && !loadingDupxFolders) {
                          void loadDupxFolders(dupxRunId);
                        }
                      }}
                      style={{
                        padding: "7px 14px",
                        fontSize: "12px",
                        fontWeight: dupxViewMode === "folders" ? 700 : 500,
                        backgroundColor: dupxViewMode === "folders" ? "var(--accent-primary)" : "transparent",
                        color: dupxViewMode === "folders" ? "#fff" : "var(--text-secondary)",
                        border: "1px solid var(--border-subtle)",
                        borderRadius: "6px",
                        cursor: "pointer",
                      }}
                    >
                      📁 Bước 1: Dọn Thư Mục Trùng 100% ({dupxFolders.length})
                    </button>
                    <button
                      onClick={() => setDupxViewMode("files")}
                      style={{
                        padding: "7px 14px",
                        fontSize: "12px",
                        fontWeight: dupxViewMode === "files" ? 700 : 500,
                        backgroundColor: dupxViewMode === "files" ? "var(--accent-primary)" : "transparent",
                        color: dupxViewMode === "files" ? "#fff" : "var(--text-secondary)",
                        border: "1px solid var(--border-subtle)",
                        borderRadius: "6px",
                        cursor: "pointer",
                      }}
                    >
                      📄 Bước 2: Dọn Từng Tệp Trùng Lẻ ({dupxSummary?.groups_found.toLocaleString() ?? dupxGroups.length})
                    </button>
                  </div>

                  {dupxViewMode === "folders" && dupxFolders.length > 0 && (() => {
                    const selectedFolders = dupxFolders.filter((fg) =>
                      selectedFolderGroupIds.has(fg.folder_group_id)
                    );
                    const selectedBytes = selectedFolders.reduce((a, f) => a + f.reclaimable_bytes, 0);
                    return (
                      <button
                        onClick={() => {
                          const selectedDeletePaths = selectedFolders.flatMap((fg) =>
                            fg.copies.filter((c) => !c.keep).map((c) => c.path)
                          );
                          void handleDupxMakeFolderPlans(selectedDeletePaths);
                        }}
                        disabled={selectedFolderGroupIds.size === 0 || makingDupxPlans}
                        style={{
                          padding: "7px 14px",
                          fontSize: "12px",
                          fontWeight: 600,
                          backgroundColor:
                            selectedFolderGroupIds.size === 0 || makingDupxPlans
                              ? "var(--border-default)"
                              : "#ef4444",
                          color: "#fff",
                          border: "none",
                          borderRadius: "6px",
                          cursor:
                            selectedFolderGroupIds.size === 0 || makingDupxPlans
                              ? "not-allowed"
                              : "pointer",
                        }}
                      >
                        {makingDupxPlans
                          ? "⏳ Đang chuẩn bị..."
                          : `🗑️ Xóa Thư Mục Đã Chọn (${selectedFolderGroupIds.size} nhóm · ${formatSize(selectedBytes)})`}
                      </button>
                    );
                  })()}
                </div>
              )}

              {dupxGroups.length > 0 && (
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px", flexWrap: "wrap" }}>
                    <div style={{ display: "flex", gap: "8px" }}>
                      <button
                        onClick={() => {
                          setDupxViewMode("folders");
                          if (dupxRunId && dupxFolders.length === 0 && !loadingDupxFolders) {
                            void loadDupxFolders(dupxRunId);
                          }
                        }}
                        style={{
                          padding: "7px 14px",
                          fontSize: "12px",
                          fontWeight: dupxViewMode === "folders" ? 700 : 500,
                          backgroundColor: dupxViewMode === "folders" ? "var(--accent-primary)" : "transparent",
                          color: dupxViewMode === "folders" ? "#fff" : "var(--text-secondary)",
                          border: "1px solid var(--border-subtle)",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        📁 Bước 1: Dọn Thư Mục Trùng 100% ({dupxFolders.length})
                      </button>
                      <button
                        onClick={() => setDupxViewMode("files")}
                        style={{
                          padding: "7px 14px",
                          fontSize: "12px",
                          fontWeight: dupxViewMode === "files" ? 700 : 500,
                          backgroundColor: dupxViewMode === "files" ? "var(--accent-primary)" : "transparent",
                          color: dupxViewMode === "files" ? "#fff" : "var(--text-secondary)",
                          border: "1px solid var(--border-subtle)",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        📄 Bước 2: Dọn Từng Tệp Trùng Lẻ ({dupxSummary?.groups_found.toLocaleString() ?? dupxGroups.length})
                      </button>
                    </div>

                    {dupxViewMode === "folders" && dupxFolders.length > 0 && (() => {
                      const selectedFolders = dupxFolders.filter((fg) =>
                        selectedFolderGroupIds.has(fg.folder_group_id)
                      );
                      const selectedBytes = selectedFolders.reduce((a, f) => a + f.reclaimable_bytes, 0);
                      return (
                        <button
                          onClick={() => {
                            const selectedDeletePaths = selectedFolders.flatMap((fg) =>
                              fg.copies.filter((c) => !c.keep).map((c) => c.path)
                            );
                            void handleDupxMakeFolderPlans(selectedDeletePaths);
                          }}
                          disabled={selectedFolderGroupIds.size === 0 || makingDupxPlans}
                          style={{
                            padding: "7px 14px",
                            fontSize: "12px",
                            fontWeight: 600,
                            backgroundColor:
                              selectedFolderGroupIds.size === 0 || makingDupxPlans
                                ? "var(--border-default)"
                                : "#ef4444",
                            color: "#fff",
                            border: "none",
                            borderRadius: "6px",
                            cursor:
                              selectedFolderGroupIds.size === 0 || makingDupxPlans
                                ? "not-allowed"
                                : "pointer",
                          }}
                        >
                          {makingDupxPlans
                            ? "⏳ Đang chuẩn bị..."
                            : `🗑️ Xóa Thư Mục Đã Chọn (${selectedFolderGroupIds.size} nhóm · ${formatSize(selectedBytes)})`}
                        </button>
                      );
                    })()}
                  </div>
                      )}

                      {/* Bảng Danh Sách Thư Mục Trùng 100% (Bước 1) */}
                      {dupxGroups.length > 0 && dupxViewMode === "folders" ? (
                        <div style={{ display: "flex", gap: "16px", flex: 1, minHeight: "450px" }}>
                          <div
                            style={{
                              flex: 1,
                              backgroundColor: "var(--bg-surface)",
                              borderRadius: "8px",
                              border: "1px solid var(--border-subtle)",
                              display: "flex",
                              flexDirection: "column",
                              overflow: "hidden",
                            }}
                          >
                            <div
                              style={{
                                padding: "12px 16px",
                                borderBottom: "1px solid var(--border-subtle)",
                                fontWeight: 700,
                                fontSize: "13px",
                                display: "flex",
                                justifyContent: "space-between",
                                alignItems: "center",
                              }}
                            >
                              <label style={{ display: "flex", alignItems: "center", gap: "8px", cursor: "pointer" }}>
                                <input
                                  type="checkbox"
                                  checked={dupxFolders.length > 0 && selectedFolderGroupIds.size === dupxFolders.length}
                                  onChange={(e) => {
                                    if (e.target.checked) {
                                      setSelectedFolderGroupIds(new Set(dupxFolders.map((f) => f.folder_group_id)));
                                    } else {
                                      setSelectedFolderGroupIds(new Set());
                                    }
                                  }}
                                />
                                <span>Thư Mục Trùng Khớp 100% ({dupxFolders.length})</span>
                              </label>
                              {dupxRunId && (
                                <button
                                  onClick={() => void loadDupxFolders(dupxRunId)}
                                  disabled={loadingDupxFolders}
                                  style={{
                                    padding: "4px 10px",
                                    fontSize: "11px",
                                    backgroundColor: "transparent",
                                    border: "1px solid var(--border-subtle)",
                                    borderRadius: "4px",
                                    cursor: "pointer",
                                    color: "var(--text-secondary)",
                                  }}
                                >
                                  {loadingDupxFolders ? "⏳ Đang quét..." : "🔄 Phân tích lại"}
                                </button>
                              )}
                            </div>
                            <div style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column" }}>
                              {loadingDupxFolders ? (
                                <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)" }}>
                                  ⏳ Đang phân tích cây thư mục trùng 100% (không cần băm lại)...
                                </div>
                              ) : dupxFolders.length === 0 ? (
                                <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)", lineHeight: 1.6 }}>
                                  ✅ Không còn thư mục nào trùng khớp hoàn toàn 100%.<br />
                                  Bạn có thể chuyển sang <strong>Bước 2: Dọn Từng Tệp Trùng Lẻ</strong> ở trên.
                                </div>
                              ) : (
                                dupxFolders.map((fg) => {
                                  const isSelected = selectedFolderGroupId === fg.folder_group_id;
                                  const isChecked = selectedFolderGroupIds.has(fg.folder_group_id);
                                  const firstPath = fg.copies[0]?.path;
                                  const fgRisk = assessPathRisk(firstPath || fg.folder_name, true);
                                  return (
                                    <div
                                      key={fg.folder_group_id}
                                      onClick={() => setSelectedFolderGroupId(fg.folder_group_id)}
                                      onContextMenu={(e) => firstPath && openPathContextMenu(e, firstPath, "folder")}
                                      style={{
                                        padding: "12px 16px",
                                        borderBottom: "1px solid var(--border-subtle)",
                                        backgroundColor: isSelected ? "rgba(99, 102, 241, 0.12)" : "transparent",
                                        borderLeft: isSelected ? "3px solid var(--accent-primary)" : "3px solid transparent",
                                        cursor: "pointer",
                                      }}
                                    >
                                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px" }}>
                                        <div style={{ display: "flex", alignItems: "center", gap: "8px", minWidth: 0, flex: 1 }}>
                                          <input
                                            type="checkbox"
                                            checked={isChecked}
                                            onClick={(e) => e.stopPropagation()}
                                            onChange={(e) => {
                                              setSelectedFolderGroupIds((prev) => {
                                                const next = new Set(prev);
                                                if (e.target.checked) next.add(fg.folder_group_id);
                                                else next.delete(fg.folder_group_id);
                                                return next;
                                              });
                                            }}
                                          />
                                          <span style={{ fontWeight: 700, fontSize: "13px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                            📁 {fg.folder_name}
                                          </span>
                                        </div>
                                        <span style={{ fontSize: "12px", fontWeight: 700, color: "#10b981", whiteSpace: "nowrap" }}>
                                          +{formatSize(fg.reclaimable_bytes)}
                                        </span>
                                      </div>
                                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: "11px", color: "var(--text-muted)", marginTop: "4px", gap: "6px" }}>
                                        <span>{fg.file_count.toLocaleString()} tệp · {formatSize(fg.total_bytes)}</span>
                                        <span style={{ fontSize: "10px", padding: "1px 6px", borderRadius: "4px", backgroundColor: fgRisk.bg, color: fgRisk.color, fontWeight: 600, whiteSpace: "nowrap" }}>
                                          {fgRisk.badge}
                                        </span>
                                      </div>
                                    </div>
                                  );
                                })
                              )}
                            </div>
                          </div>

                          <div
                            style={{
                              flex: 1.5,
                              backgroundColor: "var(--bg-surface)",
                              borderRadius: "8px",
                              border: "1px solid var(--border-subtle)",
                              display: "flex",
                              flexDirection: "column",
                              overflow: "hidden",
                            }}
                          >
                            {(() => {
                              const activeFg = dupxFolders.find((f) => f.folder_group_id === selectedFolderGroupId);
                              return (
                                <>
                                  <div
                                    style={{
                                      padding: "12px 16px",
                                      borderBottom: "1px solid var(--border-subtle)",
                                      fontWeight: 700,
                                      fontSize: "13px",
                                      display: "flex",
                                      justifyContent: "space-between",
                                      alignItems: "center",
                                    }}
                                  >
                                    <span>Chi Tiết Các Thư Mục Trùng 100%</span>
                                    {activeFg && activeFg.copies.some((c) => !c.keep) && (
                                      <button
                                        onClick={() => {
                                          const delPaths = activeFg.copies.filter((c) => !c.keep).map((c) => c.path);
                                          void handleDupxMakeFolderPlans(delPaths);
                                        }}
                                        disabled={makingDupxPlans}
                                        style={{
                                          padding: "6px 12px",
                                          fontSize: "12px",
                                          fontWeight: 600,
                                          backgroundColor: makingDupxPlans ? "var(--border-default)" : "#ef4444",
                                          color: "#fff",
                                          border: "none",
                                          borderRadius: "6px",
                                          cursor: makingDupxPlans ? "not-allowed" : "pointer",
                                        }}
                                      >
                                        🗑️ Xóa {activeFg.copies.filter((c) => !c.keep).length} thư mục thừa nhóm này
                                      </button>
                                    )}
                                  </div>
                                  {!activeFg ? (
                                    <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)" }}>
                                      Chọn một nhóm thư mục bên trái để xem chi tiết.
                                    </div>
                                  ) : (
                                    <div style={{ flex: 1, overflowY: "auto", padding: "12px", display: "flex", flexDirection: "column", gap: "10px" }}>
                                      <div style={{ fontSize: "12px", color: "var(--text-secondary)", padding: "8px 12px", backgroundColor: "rgba(16, 185, 129, 0.08)", borderRadius: "6px", border: "1px solid rgba(16, 185, 129, 0.25)" }}>
                                        🛡️ Hệ thống đã đối chiếu từng tệp bên trong: <strong>100% số tệp và cấu trúc thư mục con giống hệt nhau từng byte</strong>. Sau khi dọn thư mục này, các tệp bên trong sẽ tự động được loại khỏi danh sách Bước 2.
                                      </div>
                                      {activeFg.copies.map((c) => {
                                        const risk = assessPathRisk(c.path, true);
                                        return (
                                        <div
                                          key={c.seq}
                                          onContextMenu={(e) => openPathContextMenu(e, c.path, "folder")}
                                          title="Chuột phải để sao chép đường dẫn thư mục"
                                          style={{
                                            padding: "12px",
                                            borderRadius: "6px",
                                            border: `1px solid ${c.keep ? "#10b981" : "rgba(239, 68, 68, 0.35)"}`,
                                            backgroundColor: c.keep ? "rgba(16, 185, 129, 0.06)" : "rgba(239, 68, 68, 0.04)",
                                            display: "flex",
                                            alignItems: "center",
                                            gap: "12px",
                                          }}
                                        >
                                          <button
                                            onClick={() => handleToggleFolderKeep(activeFg.folder_group_id, c.seq)}
                                            style={{
                                              padding: "6px 12px",
                                              fontSize: "11px",
                                              fontWeight: 600,
                                              borderRadius: "4px",
                                              border: c.keep ? "none" : "1px solid rgba(239, 68, 68, 0.5)",
                                              cursor: "pointer",
                                              backgroundColor: c.keep ? "#10b981" : "rgba(239, 68, 68, 0.15)",
                                              color: c.keep ? "#fff" : "#f87171",
                                              whiteSpace: "nowrap",
                                              minWidth: "110px",
                                            }}
                                          >
                                            {c.keep ? "✓ GIỮ LẠI" : "🗑️ SẼ XÓA"}
                                          </button>
                                          <div style={{ flex: 1, minWidth: 0 }}>
                                            <div style={{ display: "flex", alignItems: "center", gap: "8px", marginBottom: "4px" }}>
                                              <span style={{ fontWeight: 700, fontSize: "11px", padding: "2px 6px", backgroundColor: "var(--accent-primary)", color: "#fff", borderRadius: "4px" }}>
                                                {c.volume_key}
                                              </span>
                                              <span style={{ fontSize: "10.5px", padding: "2px 6px", borderRadius: "4px", backgroundColor: risk.bg, color: risk.color, fontWeight: 600, whiteSpace: "nowrap" }}>
                                                {risk.badge}
                                              </span>
                                              <span style={{ fontSize: "12px", fontWeight: c.keep ? 600 : 400, fontFamily: "monospace", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", color: c.keep ? "#10b981" : "var(--text-primary)" }} title={c.path}>
                                                {c.path}
                                              </span>
                                            </div>
                                            <div style={{ fontSize: "11px", color: "var(--text-muted)", display: "flex", gap: "12px" }}>
                                              <span>{c.file_count.toLocaleString()} tệp</span>
                                              <span>Tổng: {formatSize(c.total_bytes)}</span>
                                            </div>
                                            <div style={{ fontSize: "11px", color: risk.color, marginTop: "3px" }}>
                                              💡 {risk.advice}
                                            </div>
                                          </div>
                                        </div>
                                        );
                                      })}
                                    </div>
                                  )}
                                </>
                              );
                            })()}
                          </div>
                        </div>
                    ) : dupxGroups.length > 0 ? (
                                <div style={{ display: "flex", gap: "16px", flex: 1, minHeight: "450px" }}>
                                  {/* Cột Trái: Danh Sách Nhóm Phân Trang */}
                                  <div
                                    style={{
                                      flex: 1,
                                      backgroundColor: "var(--bg-surface)",
                                      borderRadius: "8px",
                                      border: "1px solid var(--border-subtle)",
                                      display: "flex",
                                      flexDirection: "column",
                                      overflow: "hidden",
                                    }}
                                  >
                                    <div
                                      style={{
                                        padding: "12px 16px",
                                        borderBottom: "1px solid var(--border-subtle)",
                                        fontWeight: 700,
                                        fontSize: "13px",
                                        display: "flex",
                                        justifyContent: "space-between",
                                        alignItems: "center",
                                      }}
                                    >
                                      <label style={{ display: "flex", alignItems: "center", gap: "8px", cursor: "pointer" }}>
                                        <input
                                          type="checkbox"
                                          checked={
                                            dupxGroups.length > 0 &&
                                            dupxGroups.every((g) => selectedDupxFileGroupIds.has(g.group_id))
                                          }
                                          onChange={(e) => {
                                            if (e.target.checked) {
                                              setSelectedDupxFileGroupIds(new Set(dupxGroups.map((g) => g.group_id)));
                                            } else {
                                              setSelectedDupxFileGroupIds(new Set());
                                            }
                                          }}
                                        />
                                        <span>Danh Sách Nhóm Trùng ({dupxGroups.length})</span>
                                      </label>
                                      <div style={{ display: "flex", gap: "6px", alignItems: "center" }}>
                                        <select
                                          value={dupxSort}
                                          onChange={(e) => {
                                            const s = e.target.value as "reclaimable_desc" | "size_desc" | "members_desc";
                                            setDupxSort(s);
                                            if (dupxRunId) {
                                              loadDupxGroupsPage(dupxRunId, 0, s);
                                            }
                                          }}
                                          style={{
                                            padding: "3px 6px",
                                            fontSize: "11px",
                                            borderRadius: "4px",
                                            backgroundColor: "var(--bg-app)",
                                            color: "var(--text-primary)",
                                            border: "1px solid var(--border-subtle)",
                                          }}
                                        >
                                          <option value="reclaimable_desc">Thu hồi ▼</option>
                                          <option value="size_desc">Kích thước ▼</option>
                                          <option value="members_desc">Số bản sao ▼</option>
                                        </select>
                                        <button
                                          onClick={() => {
                                            if (dupxPage > 0 && dupxRunId) {
                                              loadDupxGroupsPage(dupxRunId, dupxPage - 1);
                                            }
                                          }}
                                          disabled={dupxPage === 0}
                                          style={{
                                            padding: "4px 8px",
                                            fontSize: "11px",
                                            backgroundColor: "transparent",
                                            border: "1px solid var(--border-subtle)",
                                            borderRadius: "4px",
                                            cursor: dupxPage === 0 ? "not-allowed" : "pointer",
                                            color: "var(--text-secondary)",
                                          }}
                                        >
                                          ◀ Trang trước
                                        </button>
                                        <span style={{ fontSize: "11px", alignSelf: "center", color: "var(--text-muted)" }}>Trang {dupxPage + 1}</span>
                                        <button
                                          onClick={() => {
                                            if (dupxGroups.length === 50 && dupxRunId) {
                                              loadDupxGroupsPage(dupxRunId, dupxPage + 1);
                                            }
                                          }}
                                          disabled={dupxGroups.length < 50}
                                          style={{
                                            padding: "4px 8px",
                                            fontSize: "11px",
                                            backgroundColor: "transparent",
                                            border: "1px solid var(--border-subtle)",
                                            borderRadius: "4px",
                                            cursor: dupxGroups.length < 50 ? "not-allowed" : "pointer",
                                            color: "var(--text-secondary)",
                                          }}
                                        >
                                          Trang sau ▶
                                        </button>
                                      </div>
                                    </div>

                                    <div style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column" }}>
                                      {dupxGroups.map((g) => {
                                        const isSelected = selectedDupxGroupId === g.group_id;
                                        return (
                                          <div
                                            key={g.group_id}
                                            onClick={() => {
                                              setSelectedDupxGroupId(g.group_id);
                                              if (dupxRunId) {
                                                loadDupxGroupMembers(dupxRunId, g.group_id);
                                              }
                                            }}
                                            style={{
                                              padding: "12px 16px",
                                              borderBottom: "1px solid var(--border-subtle)",
                                              backgroundColor: isSelected ? "rgba(99, 102, 241, 0.12)" : "transparent",
                                              borderLeft: isSelected ? "3px solid var(--accent-primary)" : "3px solid transparent",
                                              cursor: "pointer",
                                              transition: "background-color 0.15s ease",
                                            }}
                                          >
                                            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                              <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                                <input
                                                  type="checkbox"
                                                  checked={selectedDupxFileGroupIds.has(g.group_id)}
                                                  onClick={(e) => e.stopPropagation()}
                                                  onChange={(e) => {
                                                    setSelectedDupxFileGroupIds((prev) => {
                                                      const next = new Set(prev);
                                                      if (e.target.checked) next.add(g.group_id);
                                                      else next.delete(g.group_id);
                                                      return next;
                                                    });
                                                  }}
                                                />
                                                <span style={{ fontWeight: 600, fontSize: "13px" }}>Nhóm #{g.group_id}</span>
                                                <span
                                                  style={{
                                                    fontSize: "11px",
                                                    padding: "2px 6px",
                                                    backgroundColor: "rgba(99, 102, 241, 0.15)",
                                                    color: "var(--accent-primary)",
                                                    borderRadius: "4px",
                                                    fontWeight: 600,
                                                  }}
                                                >
                                                  {g.volumes_count} ổ đĩa
                                                </span>
                                                {g.needs_choice && (
                                                  <span
                                                    style={{
                                                      fontSize: "11px",
                                                      padding: "2px 6px",
                                                      backgroundColor: "rgba(245, 158, 11, 0.2)",
                                                      color: "#f59e0b",
                                                      borderRadius: "4px",
                                                      fontWeight: 600,
                                                    }}
                                                  >
                                                    ⚠️ Cần chọn
                                                  </span>
                                                )}
                                              </div>
                                              <span style={{ fontSize: "12px", fontWeight: 700, color: "#10b981" }}>
                                                +{fmtSize(g.reclaimable_bytes)}
                                              </span>
                                            </div>
                                            <div style={{ display: "flex", justifyContent: "space-between", fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
                                              <span>Mỗi bản: {fmtSize(g.size)}</span>
                                              <span>{g.members_count} bản sao</span>
                                            </div>
                                          </div>
                                        );
                                      })}
                                    </div>
                                  </div>

                                  {/* Cột Phải: Chi Tiết Thành Viên & Nút Đổi Bản Giữ */}
                                  <div
                                    style={{
                                      flex: 1.5,
                                      backgroundColor: "var(--bg-surface)",
                                      borderRadius: "8px",
                                      border: "1px solid var(--border-subtle)",
                                      display: "flex",
                                      flexDirection: "column",
                                      overflow: "hidden",
                                    }}
                                  >
                                    <div
                                      style={{
                                        padding: "12px 16px",
                                        borderBottom: "1px solid var(--border-subtle)",
                                        fontWeight: 700,
                                        fontSize: "13px",
                                        display: "flex",
                                        justifyContent: "space-between",
                                        alignItems: "center",
                                        gap: "10px",
                                      }}
                                    >
                                      <div>
                                        <span>Chi Tiết Các Bản Sao Trong Nhóm</span>
                                        {selectedDupxGroupId !== null && (
                                          <span style={{ fontSize: "11px", color: "var(--text-muted)", marginLeft: "8px", fontWeight: 500 }}>
                                            Nhóm #{selectedDupxGroupId} · {dupxGroupMembers.filter((m) => !m.keep).length}/{dupxGroupMembers.length} tệp sẽ xóa
                                          </span>
                                        )}
                                      </div>
                                      {selectedDupxGroupId !== null && dupxGroupMembers.some((m) => !m.keep) && (
                                        <button
                                          onClick={() => void handleDupxMakePlans([selectedDupxGroupId])}
                                          disabled={makingDupxPlans}
                                          style={{
                                            padding: "6px 12px",
                                            fontSize: "12px",
                                            fontWeight: 600,
                                            backgroundColor: makingDupxPlans ? "var(--border-default)" : "#ef4444",
                                            color: "#fff",
                                            border: "none",
                                            borderRadius: "6px",
                                            cursor: makingDupxPlans ? "not-allowed" : "pointer",
                                            whiteSpace: "nowrap",
                                          }}
                                        >
                                          {makingDupxPlans ? "⏳ Đang chuẩn bị..." : `🗑️ Xóa ${dupxGroupMembers.filter((m) => !m.keep).length} bản thừa nhóm này`}
                                        </button>
                                      )}
                                    </div>
                                    {loadingDupxMembers ? (
                                      <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)" }}>
                                        ⏳ Đang tải danh sách thành viên...
                                      </div>
                                    ) : dupxGroupMembers.length === 0 ? (
                                      <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)" }}>
                                        Chọn một nhóm bên trái để xem các bản trùng xuyên ổ.
                                      </div>
                                    ) : (
                                      <div style={{ flex: 1, overflowY: "auto", padding: "12px", display: "flex", flexDirection: "column", gap: "10px" }}>
                                        {dupxGroupMembers.map((m) => {
                                          const risk = assessPathRisk(m.path, false);
                                          return (
                                          <div
                                            key={m.seq}
                                            onContextMenu={(e) => openPathContextMenu(e, m.path, "file")}
                                            title="Chuột phải để sao chép đường dẫn tệp"
                                            style={{
                                              padding: "12px",
                                              borderRadius: "6px",
                                              border: `1px solid ${m.keep ? "#10b981" : "rgba(239, 68, 68, 0.35)"}`,
                                              backgroundColor: m.keep ? "rgba(16, 185, 129, 0.06)" : "rgba(239, 68, 68, 0.04)",
                                              display: "flex",
                                              alignItems: "center",
                                              gap: "12px",
                                            }}
                                          >
                                            <button
                                              onClick={() => void handleDupxToggleKeep(m.seq)}
                                              style={{
                                                padding: "6px 12px",
                                                fontSize: "11px",
                                                fontWeight: 600,
                                                borderRadius: "4px",
                                                border: m.keep ? "none" : "1px solid rgba(239, 68, 68, 0.5)",
                                                cursor: "pointer",
                                                backgroundColor: m.keep ? "#10b981" : "rgba(239, 68, 68, 0.15)",
                                                color: m.keep ? "#fff" : "#f87171",
                                                whiteSpace: "nowrap",
                                                minWidth: "110px",
                                              }}
                                            >
                                              {m.keep ? "✓ GIỮ LẠI" : "🗑️ SẼ XÓA"}
                                            </button>
                                            <div style={{ flex: 1, minWidth: 0 }}>
                                              <div style={{ display: "flex", alignItems: "center", gap: "8px", marginBottom: "4px" }}>
                                                <span style={{ fontWeight: 700, fontSize: "11px", padding: "2px 6px", backgroundColor: "var(--accent-primary)", color: "#fff", borderRadius: "4px" }}>
                                                  {m.volume_key}
                                                </span>
                                                <span style={{ fontSize: "10.5px", padding: "2px 6px", borderRadius: "4px", backgroundColor: risk.bg, color: risk.color, fontWeight: 600, whiteSpace: "nowrap" }}>
                                                  {risk.badge}
                                                </span>
                                                <span style={{ fontSize: "12px", fontWeight: m.keep ? 600 : 400, fontFamily: "monospace", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", color: m.keep ? "#10b981" : "var(--text-primary)" }} title={m.path}>
                                                  {m.path}
                                                </span>
                                              </div>
                                              <div style={{ fontSize: "11px", color: "var(--text-muted)", display: "flex", gap: "12px" }}>
                                                <span>{fmtSize(m.size)}</span>
                                                <span>Sửa: {m.modified_at ? new Date(m.modified_at * 1000).toLocaleString("vi-VN") : "Không rõ"}</span>
                                              </div>
                                              <div style={{ fontSize: "11px", color: risk.color, marginTop: "3px" }}>
                                                💡 {risk.advice}
                                              </div>
                                            </div>
                                          </div>
                                          );
                                        })}
                                      </div>
                                    )}
                                  </div>
                                </div>
                              ) : (
                                <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)", backgroundColor: "var(--bg-surface)", borderRadius: "10px" }}>
                                  Chọn ổ đĩa và bấm "Quét Trùng" để bắt đầu đối soát BLAKE3 xuyên ổ.
                                </div>
                              )}
                      {dupxPlans && (
                        <CleanupPlanModal
                          plans={dupxPlans}
                          executing={executingDupxPlans}
                          onCancel={() => setDupxPlans(null)}
                          onConfirmExecute={handleExecuteDupxPlans}
                        />
                      )}

                            </>
                          ) : null}
                        </div>
              ) : activeCleanerPage === "apps" ? (
                <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", backgroundColor: "var(--bg-surface)", padding: "12px 18px", borderRadius: "10px", border: "1px solid var(--border-subtle)" }}>
                    <div style={{ display: "flex", gap: "8px" }}>
                      <button
                        onClick={() => {
                          setUninstallV2(true);
                          if (installedApps.length === 0) void loadInstalledApps();
                        }}
                        style={{
                          padding: "7px 14px",
                          fontSize: "12.5px",
                          fontWeight: 600,
                          borderRadius: "6px",
                          border: "1px solid var(--border-subtle)",
                          backgroundColor: uninstallV2 ? "var(--accent-primary)" : "var(--bg-elevated)",
                          color: uninstallV2 ? "#fff" : "var(--text-primary)",
                          cursor: "pointer",
                        }}
                      >
                        🛡️ Gỡ Cài Đặt Sâu (V2)
                      </button>
                      <button
                        onClick={() => setUninstallV2(false)}
                        style={{
                          padding: "7px 14px",
                          fontSize: "12.5px",
                          fontWeight: 600,
                          borderRadius: "6px",
                          border: "1px solid var(--border-subtle)",
                          backgroundColor: !uninstallV2 ? "var(--accent-primary)" : "var(--bg-elevated)",
                          color: !uninstallV2 ? "#fff" : "var(--text-primary)",
                          cursor: "pointer",
                        }}
                      >
                        📦 Tàn Dư Mồ Côi (Cũ)
                      </button>
                    </div>
                    <span style={{ fontSize: "11.5px", color: "var(--text-muted)" }}>
                      Lưu ý: Ứng dụng từ Microsoft Store hãy gỡ trong Cài đặt Windows.
                    </span>
                  </div>

                  {!uninstallV2 ? (
                    <div style={{ padding: "24px", backgroundColor: "var(--bg-surface)", borderRadius: "10px", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <div>
                        <h4 style={{ margin: 0, fontSize: "14px", fontWeight: 700 }}>Tàn Dư Mồ Côi (Cũ)</h4>
                        <p style={{ margin: "4px 0 0", fontSize: "12px", color: "var(--text-secondary)" }}>Tìm thấy {leftovers.length} thư mục tàn dư cũ.</p>
                      </div>
                      <button onClick={handleScanLeftovers} disabled={loading} style={{ padding: "8px 16px", fontSize: "12.5px", fontWeight: 600, backgroundColor: "var(--accent-primary)", color: "#fff", border: "none", borderRadius: "6px", cursor: "pointer" }}>Quét Lại</button>
                    </div>
                  ) : (
                    <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
                      <div style={{ backgroundColor: "var(--bg-surface)", padding: "14px 18px", borderRadius: "10px", border: "1px solid var(--border-subtle)", display: "flex", flexWrap: "wrap", gap: "12px", alignItems: "center", justifyContent: "space-between" }}>
                        <div style={{ display: "flex", gap: "10px", alignItems: "center", flex: 1, minWidth: "240px" }}>
                          <input type="text" placeholder="Tìm ứng dụng hoặc nhà phát hành..." value={appSearchQuery} onChange={(e) => setAppSearchQuery(e.target.value)} style={{ flex: 1, padding: "8px 12px", fontSize: "13px", borderRadius: "6px", border: "1px solid var(--border-subtle)", backgroundColor: "var(--bg-elevated)", color: "var(--text-primary)" }} />
                          <select value={appSort} onChange={(e) => setAppSort(e.target.value as "name" | "size")} style={{ padding: "8px 12px", fontSize: "12.5px", borderRadius: "6px", border: "1px solid var(--border-subtle)", backgroundColor: "var(--bg-elevated)", color: "var(--text-primary)" }}>
                            <option value="size">Sắp xếp: Dung lượng</option>
                            <option value="name">Sắp xếp: Tên (A-Z)</option>
                          </select>
                        </div>
                        <label style={{ display: "flex", alignItems: "center", gap: "6px", fontSize: "12.5px", cursor: "pointer", color: "var(--text-secondary)" }}>
                          <input type="checkbox" checked={includeHiddenApps} onChange={(e) => { const next = e.target.checked; setIncludeHiddenApps(next); void loadInstalledApps(next); }} />
                          Hiện cả mục ẩn
                        </label>
                      </div>

                      {lastNotCompletedAppId && (
                        <div style={{ backgroundColor: "rgba(245, 158, 11, 0.12)", border: "1px solid rgba(245, 158, 11, 0.4)", borderRadius: "10px", padding: "14px 18px", display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px" }}>
                          <div style={{ fontSize: "13px", color: "var(--text-primary)" }}>
                            <strong>⚠️ Trình gỡ gốc đã thoát hoặc chưa xóa khóa Registry.</strong> Nếu bạn đã hoàn tất gỡ ứng dụng, bấm nút bên phải để quét tàn dư tệp qua Kho Cách Ly S04.
                          </div>
                          <button onClick={() => void handleScanS11Leftovers(lastNotCompletedAppId)} style={{ padding: "8px 14px", fontSize: "12.5px", fontWeight: 600, backgroundColor: "#f59e0b", color: "#111827", border: "none", borderRadius: "6px", cursor: "pointer", whiteSpace: "nowrap" }}>
                            Tôi đã gỡ xong — Quét tàn dư
                          </button>
                        </div>
                      )}

                      {s11Leftovers && (
                        <div style={{ backgroundColor: "var(--bg-surface)", border: "1px solid var(--accent-primary)", borderRadius: "10px", padding: "16px 20px", display: "flex", flexDirection: "column", gap: "12px" }}>
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "12px" }}>
                            <div>
                              <h4 style={{ fontSize: "14px", fontWeight: 700 }}>🧹 Tàn dư sau khi gỡ: {s11Leftovers.app_name}</h4>
                              <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>Chỉ khớp chính xác tên thư mục. Các mục trong AppData/ProgramData không được chọn sẵn.</p>
                            </div>
                            <div style={{ display: "flex", gap: "8px" }}>
                              <button onClick={() => setS11Leftovers(null)} style={{ padding: "7px 12px", fontSize: "12px", borderRadius: "6px", border: "1px solid var(--border-subtle)", backgroundColor: "var(--bg-elevated)", color: "var(--text-secondary)", cursor: "pointer" }}>Đóng</button>
                              <button onClick={() => void handleCleanS11Leftovers()} disabled={selectedS11Leftovers.size === 0 || loading} style={{ padding: "7px 14px", fontSize: "12.5px", fontWeight: 600, borderRadius: "6px", border: "none", backgroundColor: selectedS11Leftovers.size === 0 ? "var(--border-default)" : "#10b981", color: "#fff", cursor: selectedS11Leftovers.size === 0 ? "not-allowed" : "pointer" }}>
                                🛡️ Chuyển vào Kho Cách Ly ({selectedS11Leftovers.size})
                              </button>
                            </div>
                          </div>
                          {s11Leftovers.candidates.length === 0 ? (
                            <div style={{ fontSize: "12.5px", color: "var(--text-muted)" }}>✅ Không phát hiện thư mục tàn dư nào trên đĩa.</div>
                          ) : (
                            <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                              {s11Leftovers.candidates.map((cand) => (
                                <label key={cand.path} style={{ display: "flex", alignItems: "flex-start", gap: "10px", padding: "10px 12px", borderRadius: "8px", backgroundColor: "var(--bg-elevated)", border: "1px solid var(--border-subtle)", cursor: "pointer" }}>
                                  <input type="checkbox" checked={selectedS11Leftovers.has(cand.path)} onChange={(e) => { setSelectedS11Leftovers((prev) => { const next = new Set(prev); if (e.target.checked) next.add(cand.path); else next.delete(cand.path); return next; }); }} style={{ marginTop: "3px" }} />
                                  <div style={{ flex: 1 }}>
                                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                      <span style={{ fontSize: "12.5px", fontWeight: 600, wordBreak: "break-all" }}>📁 {cand.path}</span>
                                      <span style={{ fontSize: "12px", fontWeight: 700, whiteSpace: "nowrap", marginLeft: "10px" }}>{fmtSize(cand.bytes)} ({cand.files} tệp)</span>
                                    </div>
                                    <div style={{ display: "flex", gap: "8px", marginTop: "4px", fontSize: "11px", color: "var(--text-muted)" }}>
                                      <span>Nguồn: {cand.root}</span>
                                      <span>• Độ tin cậy: {cand.confidence === "high" ? "Cao" : "Trung bình"}</span>
                                      {cand.may_contain_user_data && (
                                        <span style={{ color: "#f59e0b", fontWeight: 600 }}>
                                          ⚠️ Có thể chứa cấu hình / dữ liệu người dùng
                                        </span>
                                      )}
                                    </div>
                                  </div>
                                </label>
                              ))}
                            </div>
                          )}

                          {s11Leftovers.registry_remaining.length > 0 && (
                            <div
                              style={{
                                padding: "10px 12px",
                                borderRadius: "6px",
                                backgroundColor: "rgba(59, 130, 246, 0.08)",
                                border: "1px solid rgba(59, 130, 246, 0.25)",
                                fontSize: "11.5px",
                                color: "var(--text-secondary)",
                              }}
                            >
                              <strong>ℹ️ Khóa Registry còn lại (chỉ đọc, không tự ý xóa):</strong>
                              <ul style={{ margin: "4px 0 0 18px", padding: 0 }}>
                                {s11Leftovers.registry_remaining.map((rk) => (
                                  <li key={rk} style={{ wordBreak: "break-all" }}>{rk}</li>
                                ))}
                              </ul>
                            </div>
                          )}
                        </div>
                      )}

                      {/* Installed Apps List */}
                      {loadingApps ? (
                        <div style={{ padding: "36px", textAlign: "center", color: "var(--text-secondary)", backgroundColor: "var(--bg-surface)", borderRadius: "10px" }}>
                          ⏳ Đang đọc danh sách ứng dụng từ Windows Registry...
                        </div>
                      ) : (
                        (() => {
                          const q = appSearchQuery.trim().toLowerCase();
                          const filtered = installedApps
                            .filter(
                              (a) =>
                                !q ||
                                a.name.toLowerCase().includes(q) ||
                                a.publisher.toLowerCase().includes(q) ||
                                a.install_location.toLowerCase().includes(q)
                            )
                            .sort((a, b) => {
                              if (appSort === "size") {
                                const sa = a.real_size ?? a.estimated_size ?? 0;
                                const sb = b.real_size ?? b.estimated_size ?? 0;
                                return sb - sa;
                              }
                              return a.name.localeCompare(b.name);
                            });

                          if (filtered.length === 0) {
                            return (
                              <div style={{ padding: "36px", textAlign: "center", color: "var(--text-muted)", backgroundColor: "var(--bg-surface)", borderRadius: "10px" }}>
                                Không tìm thấy ứng dụng nào phù hợp. Bấm "Làm Mới Ứng Dụng" ở góc trên để tải lại.
                              </div>
                            );
                          }

                          return (
                            <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                              {filtered.map((app) => {
                                const isBlocked = app.class === "blocked";
                                const isWarn = app.class === "warn";
                                const isHidden = app.class === "hidden";
                                return (
                                  <div
                                    key={app.id}
                                    style={{
                                      backgroundColor: "var(--bg-surface)",
                                      border: "1px solid var(--border-subtle)",
                                      borderRadius: "10px",
                                      padding: "14px 18px",
                                      display: "flex",
                                      justifyContent: "space-between",
                                      alignItems: "center",
                                      gap: "14px",
                                    }}
                                  >
                                    <div style={{ flex: 1, minWidth: 0 }}>
                                      <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                        <span style={{ fontSize: "14px", fontWeight: 700 }}>{app.name}</span>
                                        {app.version && (
                                          <span style={{ fontSize: "11.5px", color: "var(--text-muted)" }}>v{app.version}</span>
                                        )}
                                        <span
                                          style={{
                                            fontSize: "10.5px",
                                            padding: "2px 6px",
                                            borderRadius: "4px",
                                            backgroundColor: "var(--bg-elevated)",
                                            color: "var(--text-secondary)",
                                            border: "1px solid var(--border-subtle)",
                                          }}
                                        >
                                          {app.scope_label}
                                        </span>
                                        {isBlocked && (
                                          <span style={{ fontSize: "11px", padding: "2px 7px", borderRadius: "4px", backgroundColor: "rgba(239, 68, 68, 0.15)", color: "#ef4444", fontWeight: 600 }}>
                                            🚫 Bị chặn
                                          </span>
                                        )}
                                        {isWarn && (
                                          <span style={{ fontSize: "11px", padding: "2px 7px", borderRadius: "4px", backgroundColor: "rgba(245, 158, 11, 0.15)", color: "#f59e0b", fontWeight: 600 }}>
                                            ⚠️ Thành phần quan trọng
                                          </span>
                                        )}
                                        {isHidden && (
                                          <span style={{ fontSize: "11px", padding: "2px 7px", borderRadius: "4px", backgroundColor: "rgba(100, 116, 139, 0.15)", color: "var(--text-muted)", fontWeight: 600 }}>
                                            👁️ Mục ẩn
                                          </span>
                                        )}
                                        {app.is_running && (
                                          <span style={{ fontSize: "11px", padding: "2px 7px", borderRadius: "4px", backgroundColor: "rgba(59, 130, 246, 0.15)", color: "#3b82f6", fontWeight: 600 }}>
                                            🟢 Đang chạy
                                          </span>
                                        )}
                                      </div>

                                      <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "4px", display: "flex", gap: "12px", flexWrap: "wrap" }}>
                                        <span>🏢 {app.publisher || "Không rõ nhà phát hành"}</span>
                                        <span>
                                          💾{" "}
                                          {app.real_size != null
                                            ? `Thực tế: ${fmtSize(app.real_size)}`
                                            : app.estimated_size != null
                                              ? `Ước tính Registry: ${fmtSize(app.estimated_size)}`
                                              : "Không rõ dung lượng"}
                                        </span>
                                      </div>

                                      {app.install_location && (
                                        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "3px", wordBreak: "break-all" }}>
                                          📁 {app.install_location}
                                        </div>
                                      )}

                                      {app.blocked_reason && (
                                        <div style={{ fontSize: "11.5px", color: "#ef4444", marginTop: "4px" }}>
                                          ⛔ {app.blocked_reason}
                                        </div>
                                      )}
                                      {!app.blocked_reason && app.warnings.length > 0 && (
                                        <div style={{ fontSize: "11.5px", color: "#f59e0b", marginTop: "4px" }}>
                                          {app.warnings.join(" • ")}
                                        </div>
                                      )}
                                    </div>

                                    <button
                                      onClick={() => void handlePrepareUninstall(app.id)}
                                      disabled={isBlocked || uninstallRunningState !== null}
                                      style={{
                                        padding: "7px 14px",
                                        fontSize: "12.5px",
                                        fontWeight: 600,
                                        borderRadius: "6px",
                                        border: "1px solid var(--danger)",
                                        backgroundColor: isBlocked ? "var(--bg-elevated)" : "rgba(239, 68, 68, 0.12)",
                                        color: isBlocked ? "var(--text-muted)" : "var(--danger)",
                                        cursor: isBlocked || uninstallRunningState !== null ? "not-allowed" : "pointer",
                                        whiteSpace: "nowrap",
                                      }}
                                    >
                                      Gỡ cài đặt
                                    </button>
                                  </div>
                                );
                              })}
                            </div>
                          );
                        })()
                      )}

                      {/* Preview & Confirm Modal */}
                      {activeUninstallPlan && (
                        <div
                          style={{
                            position: "fixed",
                            inset: 0,
                            backgroundColor: "rgba(0, 0, 0, 0.6)",
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "center",
                            zIndex: 9999,
                            padding: "20px",
                          }}
                        >
                          <div
                            style={{
                              backgroundColor: "var(--bg-surface)",
                              border: "1px solid var(--border-default)",
                              borderRadius: "12px",
                              padding: "22px 24px",
                              maxWidth: "580px",
                              width: "100%",
                              display: "flex",
                              flexDirection: "column",
                              gap: "14px",
                            }}
                          >
                            <h3 style={{ fontSize: "16px", fontWeight: 700, margin: 0 }}>
                              🛡️ Xác nhận chạy trình gỡ gốc: {activeUninstallPlan.app_name}
                            </h3>
                            <div style={{ fontSize: "12.5px", color: "var(--text-secondary)" }}>
                              <div>Phiên bản: {activeUninstallPlan.app_version || "Không rõ"} • {activeUninstallPlan.app_publisher || "Không rõ"}</div>
                              {activeUninstallPlan.install_location && (
                                <div style={{ marginTop: "4px", wordBreak: "break-all" }}>
                                  Thư mục cài đặt: {activeUninstallPlan.install_location}
                                </div>
                              )}
                            </div>

                            <div
                              style={{
                                backgroundColor: "var(--bg-elevated)",
                                border: "1px solid var(--border-subtle)",
                                borderRadius: "8px",
                                padding: "10px 12px",
                                fontSize: "12px",
                                fontFamily: "monospace",
                                wordBreak: "break-all",
                              }}
                            >
                              {activeUninstallPlan.full_command}
                            </div>

                            {activeUninstallPlan.warnings.length > 0 && (
                              <div
                                style={{
                                  backgroundColor: "rgba(245, 158, 11, 0.12)",
                                  border: "1px solid rgba(245, 158, 11, 0.35)",
                                  borderRadius: "8px",
                                  padding: "10px 12px",
                                  fontSize: "12px",
                                  color: "#f59e0b",
                                }}
                              >
                                {activeUninstallPlan.warnings.map((w, idx) => (
                                  <div key={idx}>⚠️ {w}</div>
                                ))}
                              </div>
                            )}

                            <div
                              style={{
                                backgroundColor: "rgba(239, 68, 68, 0.1)",
                                border: "1px solid rgba(239, 68, 68, 0.3)",
                                borderRadius: "8px",
                                padding: "10px 12px",
                                fontSize: "12px",
                                color: "#ef4444",
                                fontWeight: 600,
                              }}
                            >
                              ⛔ Lưu ý: Không hoàn tác gỡ cài đặt được sau khi trình gỡ gốc của ứng dụng chạy xong.
                            </div>

                            <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px", marginTop: "4px" }}>
                              <button
                                onClick={() => setActiveUninstallPlan(null)}
                                disabled={uninstallRunningState !== null}
                                style={{
                                  padding: "8px 16px",
                                  fontSize: "13px",
                                  borderRadius: "6px",
                                  border: "1px solid var(--border-subtle)",
                                  backgroundColor: "var(--bg-elevated)",
                                  color: "var(--text-primary)",
                                  cursor: "pointer",
                                }}
                              >
                                Hủy
                              </button>
                              <button
                                onClick={() => void handleRunUninstall()}
                                disabled={uninstallRunningState !== null}
                                style={{
                                  padding: "8px 18px",
                                  fontSize: "13px",
                                  fontWeight: 600,
                                  borderRadius: "6px",
                                  border: "none",
                                  backgroundColor: "var(--danger)",
                                  color: "#fff",
                                  cursor: uninstallRunningState !== null ? "not-allowed" : "pointer",
                                }}
                              >
                                {uninstallRunningState ? "⏳ Đang gỡ..." : "Xác nhận chạy trình gỡ gốc"}
                              </button>
                            </div>
                          </div>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              ) : activeCleanerPage === "wsl" ? (
                /* WSL2 VHDX COMPACT V2 VIEW (S07) */
                (() => {
                  const totalVhdx = wslDistros.reduce((sum, d) => sum + (d.vhdx_bytes || 0), 0);
                  const totalReclaimable = wslDistros.reduce((sum, d) => {
                    const u = wslAnalyses[d.id];
                    return u && !d.is_docker && !d.sparse && d.vhdx_bytes > u.used_bytes
                      ? sum + (d.vhdx_bytes - u.used_bytes)
                      : sum;
                  }, 0);
                  const analyzedCount = wslDistros.filter((d) => !!wslAnalyses[d.id]).length;
                  const regularCount = wslDistros.filter((d) => !d.is_docker).length;
                  const dockerCount = wslDistros.filter((d) => d.is_docker).length;

                  return (
                    <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                      {/* KPI Metrics Dashboard Cards */}
                      <div
                        style={{
                          display: "grid",
                          gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                          gap: "12px",
                        }}
                      >
                        {/* KPI 1: Bản phân phối */}
                        <div
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            padding: "16px 18px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-subtle)",
                            boxShadow: "0 1px 3px rgba(0,0,0,0.1)",
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <span style={{ fontSize: "11px", color: "var(--text-secondary)", fontWeight: 700, letterSpacing: "0.5px" }}>
                              BẢN PHÂN PHỐI WSL2
                            </span>
                            <span style={{ fontSize: "18px" }}>🐧</span>
                          </div>
                          <div style={{ fontSize: "22px", fontWeight: 800, color: "var(--text-primary)", marginTop: "6px" }}>
                            {wslDistros.length} <span style={{ fontSize: "13px", fontWeight: 500, color: "var(--text-muted)" }}>distro</span>
                          </div>
                          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
                            {regularCount} Linux OS • {dockerCount} Docker engine
                          </div>
                        </div>

                        {/* KPI 2: Tổng VHDX */}
                        <div
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            padding: "16px 18px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-subtle)",
                            boxShadow: "0 1px 3px rgba(0,0,0,0.1)",
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <span style={{ fontSize: "11px", color: "var(--text-secondary)", fontWeight: 700, letterSpacing: "0.5px" }}>
                              TỔNG DUNG LƯỢNG VHDX
                            </span>
                            <span style={{ fontSize: "18px" }}>💾</span>
                          </div>
                          <div style={{ fontSize: "22px", fontWeight: 800, color: "#60a5fa", marginTop: "6px" }}>
                            {formatSize(totalVhdx)}
                          </div>
                          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
                            Chiếm dụng thực tế trên ổ đĩa Windows
                          </div>
                        </div>

                        {/* KPI 3: Tiềm năng thu hồi */}
                        <div
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            padding: "16px 18px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-subtle)",
                            boxShadow: "0 1px 3px rgba(0,0,0,0.1)",
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <span style={{ fontSize: "11px", color: "var(--text-secondary)", fontWeight: 700, letterSpacing: "0.5px" }}>
                              CÓ THỂ GIẢI PHÓNG
                            </span>
                            <span style={{ fontSize: "18px" }}>⚡</span>
                          </div>
                          <div style={{ fontSize: "22px", fontWeight: 800, color: "#10b981", marginTop: "6px" }}>
                            {analyzedCount > 0 ? (
                              `~${formatSize(totalReclaimable)}`
                            ) : (
                              <span style={{ fontSize: "15px", fontWeight: 600, color: "var(--text-muted)" }}>
                                Nhấn "Phân tích df"
                              </span>
                            )}
                          </div>
                          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
                            {analyzedCount > 0 ? `Đã đo ${analyzedCount}/${regularCount} distro` : "Đo lượng không gian rác bên trong ext4"}
                          </div>
                        </div>

                        {/* KPI 4: Tiêu chuẩn S07 */}
                        <div
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            padding: "16px 18px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-subtle)",
                            boxShadow: "0 1px 3px rgba(0,0,0,0.1)",
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <span style={{ fontSize: "11px", color: "var(--text-secondary)", fontWeight: 700, letterSpacing: "0.5px" }}>
                              AN TOÀN CHUẨN S07
                            </span>
                            <span style={{ fontSize: "18px" }}>🛡️</span>
                          </div>
                          <div style={{ fontSize: "18px", fontWeight: 800, color: "#a78bfa", marginTop: "6px" }}>
                            Offline Diskpart
                          </div>
                          <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px" }}>
                            Chữ ký VHDX • Chặn sparse rủi ro
                          </div>
                        </div>
                      </div>

                      {/* Control & Safety Bar */}
                      <div
                        style={{
                          backgroundColor: "var(--bg-surface)",
                          padding: "14px 20px",
                          borderRadius: "10px",
                          border: "1px solid var(--border-subtle)",
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          flexWrap: "wrap",
                          gap: "12px",
                        }}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                          <span style={{ fontSize: "20px" }}>🐧</span>
                          <div>
                            <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                              <strong style={{ fontSize: "14px", color: "var(--text-primary)" }}>
                                Quy Trình Nén Đĩa Ảo WSL2 An Toàn (Offline Compact S07)
                              </strong>
                              <span
                                style={{
                                  fontSize: "11px",
                                  padding: "2px 8px",
                                  borderRadius: "10px",
                                  fontWeight: 600,
                                  backgroundColor: wslCompactV2 ? "rgba(16, 185, 129, 0.15)" : "rgba(239, 68, 68, 0.15)",
                                  color: wslCompactV2 ? "#10b981" : "#ef4444",
                                  border: `1px solid ${wslCompactV2 ? "rgba(16, 185, 129, 0.4)" : "rgba(239, 68, 68, 0.4)"}`,
                                }}
                              >
                                wsl_compact_v2: {wslCompactV2 ? "BẬT" : "TẮT"}
                              </span>
                            </div>
                            <p style={{ fontSize: "12px", color: "var(--text-secondary)", margin: "2px 0 0 0" }}>
                              Quy trình khép kín: Tắt WSL an toàn ➔ Đo dung lượng rỗng (df) ➔ Thu gọn qua Diskpart script cô lập ➔ So khớp chữ ký toàn vẹn.
                            </p>
                          </div>
                        </div>

                        <button
                          onClick={handleLoadWslDistros}
                          disabled={wslLoading || wslCompacting}
                          style={{
                            padding: "8px 16px",
                            fontSize: "12px",
                            fontWeight: 600,
                            backgroundColor: "var(--bg-surface-hover)",
                            color: "var(--text-primary)",
                            border: "1px solid var(--border-default)",
                            borderRadius: "6px",
                            cursor: wslLoading || wslCompacting ? "not-allowed" : "pointer",
                            display: "flex",
                            alignItems: "center",
                            gap: "6px",
                          }}
                        >
                          <span>{wslLoading ? "⏳" : "🔄"}</span>
                          <span>{wslLoading ? "Đang quét..." : "Quét lại bản phân phối"}</span>
                        </button>
                      </div>

                      {/* Tiến trình compact đang chạy */}
                      {wslCompacting && wslProgress && (
                        <div
                          style={{
                            backgroundColor: "rgba(245, 158, 11, 0.08)",
                            border: "1px solid #f59e0b",
                            borderRadius: "10px",
                            padding: "16px 20px",
                            display: "flex",
                            flexDirection: "column",
                            gap: "10px",
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <div style={{ display: "flex", alignItems: "center", gap: "8px", fontWeight: 700, color: "#f59e0b" }}>
                              <span>⏳</span>
                              <span>Đang thực thi thu gọn đĩa ảo... ({wslProgress.phase})</span>
                            </div>
                            <span style={{ fontSize: "12px", color: "#f59e0b", fontWeight: 600 }}>
                              ⚠️ Nút hủy bị vô hiệu hóa (S07-AC-10)
                            </span>
                          </div>
                          <div style={{ fontSize: "13px", color: "var(--text-primary)" }}>
                            {wslProgress.message}
                          </div>
                          <div style={{ fontSize: "12px", color: "#f59e0b", fontWeight: 500 }}>
                            Vui lòng KHÔNG tắt nguồn máy tính, KHÔNG rút ổ cứng hoặc đóng ứng dụng trong khi Diskpart đang thu gọn đĩa!
                          </div>
                        </div>
                      )}

                      {/* Kết quả thu gọn gần nhất */}
                      {wslResult && (
                        <div
                          style={{
                            backgroundColor: "rgba(16, 185, 129, 0.08)",
                            border: "1px solid #10b981",
                            borderRadius: "10px",
                            padding: "16px 20px",
                            display: "flex",
                            justifyContent: "space-between",
                            alignItems: "center",
                          }}
                        >
                          <div>
                            <div style={{ fontWeight: 700, color: "#10b981", fontSize: "14px" }}>
                              🎉 Thu gọn thành công bản phân phối: {wslResult.distro_name}
                            </div>
                            <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "4px" }}>
                              Dung lượng trước: <strong>{formatSize(wslResult.size_before)}</strong> → Sau khi thu gọn: <strong>{formatSize(wslResult.size_after)}</strong> | Đã giải phóng: <strong style={{ color: "#10b981" }}>{formatSize(wslResult.reclaimed_bytes)}</strong> (thời gian: {(wslResult.duration_ms / 1000).toFixed(1)}s)
                            </div>
                          </div>
                          <button
                            onClick={() => setWslResult(null)}
                            style={{
                              padding: "6px 12px",
                              fontSize: "12px",
                              backgroundColor: "transparent",
                              color: "var(--text-secondary)",
                              border: "1px solid var(--border-default)",
                              borderRadius: "4px",
                              cursor: "pointer",
                            }}
                          >
                            Đóng
                          </button>
                        </div>
                      )}

                      {/* Danh sách bản phân phối WSL */}
                      {wslDistros.length === 0 ? (
                        <div
                          style={{
                            backgroundColor: "var(--bg-surface)",
                            padding: "48px 24px",
                            borderRadius: "10px",
                            textAlign: "center",
                            color: "var(--text-muted)",
                            border: "1px solid var(--border-subtle)",
                          }}
                        >
                          <div style={{ fontSize: "40px", marginBottom: "10px" }}>🐧</div>
                          <div style={{ fontSize: "15px", fontWeight: 700, color: "var(--text-primary)" }}>
                            Chưa phát hiện bản phân phối WSL2 nào
                          </div>
                          <div style={{ fontSize: "12px", marginTop: "6px", maxWidth: "460px", margin: "6px auto 0 auto", lineHeight: "1.5" }}>
                            Nhấn nút "Quét lại bản phân phối" ở trên để truy vấn Windows Registry (Lxss). Hãy đảm bảo WSL2 đã được cài đặt và cấu hình ít nhất một bản phân phối Linux.
                          </div>
                        </div>
                      ) : (
                        <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
                          {wslDistros.map((distro) => {
                            const usage = wslAnalyses[distro.id];
                            const isAnalyzing = wslAnalyzing[distro.id];
                            const isPlanning = wslPlanning[distro.id];
                            const branding = getDistroBranding(distro.name, distro.is_docker);

                            const usedBytes = usage?.used_bytes || 0;
                            const reclaimable = usage && distro.vhdx_bytes > usedBytes ? distro.vhdx_bytes - usedBytes : 0;
                            const usedPercent = usage && distro.vhdx_bytes > 0
                              ? Math.min(100, Math.round((usedBytes / distro.vhdx_bytes) * 100))
                              : 0;
                            const reclaimPercent = usage && distro.vhdx_bytes > 0
                              ? Math.max(0, 100 - usedPercent)
                              : 0;

                            return (
                              <div
                                key={distro.id}
                                style={{
                                  backgroundColor: "var(--bg-surface)",
                                  padding: "20px 24px",
                                  borderRadius: "12px",
                                  border: "1px solid var(--border-subtle)",
                                  display: "flex",
                                  flexDirection: "column",
                                  gap: "14px",
                                  boxShadow: "0 2px 6px rgba(0,0,0,0.12)",
                                }}
                              >
                                {/* Top Header của Card Distro */}
                                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", flexWrap: "wrap", gap: "12px" }}>
                                  <div style={{ display: "flex", alignItems: "center", gap: "14px" }}>
                                    <div
                                      style={{
                                        width: "44px",
                                        height: "44px",
                                        borderRadius: "10px",
                                        backgroundColor: branding.bgColor,
                                        border: `1px solid ${branding.borderColor}`,
                                        display: "flex",
                                        alignItems: "center",
                                        justifyContent: "center",
                                        fontSize: "22px",
                                        flexShrink: 0,
                                      }}
                                    >
                                      {branding.icon}
                                    </div>

                                    <div>
                                      <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                        <span style={{ fontSize: "17px", fontWeight: 700, color: "var(--text-primary)" }}>
                                          {distro.name}
                                        </span>
                                        <span style={{ fontSize: "11px", padding: "1px 6px", borderRadius: "4px", backgroundColor: "rgba(255,255,255,0.08)", color: "var(--text-secondary)", fontWeight: 600 }}>
                                          WSL{distro.version || 2}
                                        </span>

                                        {/* Status Badge */}
                                        {distro.is_docker ? (
                                          <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: "rgba(56, 189, 248, 0.15)", color: "#38bdf8", fontWeight: 600, border: "1px solid rgba(56, 189, 248, 0.4)" }}>
                                            🐳 Docker Desktop Engine
                                          </span>
                                        ) : distro.sparse ? (
                                          <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: "rgba(245, 158, 11, 0.15)", color: "#f59e0b", fontWeight: 600, border: "1px solid rgba(245, 158, 11, 0.4)" }}>
                                            ⚠️ Đĩa Sparse (Tự co giãn)
                                          </span>
                                        ) : (
                                          <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: "rgba(16, 185, 129, 0.15)", color: "#10b981", fontWeight: 600, border: "1px solid rgba(16, 185, 129, 0.4)" }}>
                                            🛡️ Đĩa Thường (Sẵn sàng thu gọn)
                                          </span>
                                        )}
                                      </div>

                                      <div style={{ display: "flex", alignItems: "center", gap: "8px", marginTop: "4px", fontSize: "11px", color: "var(--text-muted)" }}>
                                        <span>{branding.desc}</span>
                                        <span>•</span>
                                        <span style={{ fontFamily: "monospace", color: "var(--text-secondary)" }}>
                                          ID: {distro.id.slice(0, 10)}...{distro.id.slice(-8)}
                                        </span>
                                        <button
                                          onClick={() => {
                                            navigator.clipboard.writeText(distro.id);
                                            setToastMsg(`📋 Đã sao chép Distro GUID: ${distro.id}`);
                                          }}
                                          style={{
                                            background: "none",
                                            border: "none",
                                            color: "var(--text-muted)",
                                            cursor: "pointer",
                                            fontSize: "11px",
                                            padding: "0 2px",
                                          }}
                                          title="Sao chép toàn bộ GUID"
                                        >
                                          📋
                                        </button>
                                      </div>
                                    </div>
                                  </div>

                                  {/* Dung lượng VHDX lớn, nổi bật */}
                                  <div style={{ textAlign: "right" }}>
                                    <div style={{ fontSize: "20px", fontWeight: 800, color: "var(--text-primary)", letterSpacing: "-0.5px" }}>
                                      {formatSize(distro.vhdx_bytes)}
                                    </div>
                                    <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>
                                      Dung lượng tệp VHDX trên đĩa
                                    </div>
                                  </div>
                                </div>

                                {/* Storage Visual Gauge (Thanh trạng thái dung lượng) */}
                                {!distro.is_docker && (
                                  <div style={{ marginTop: "2px" }}>
                                    {usage ? (
                                      <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: "12px" }}>
                                          <span style={{ color: "var(--text-secondary)" }}>
                                            Thực dùng trong Linux: <strong style={{ color: "var(--text-primary)" }}>{formatSize(usage.used_bytes)}</strong> ({usedPercent}%)
                                          </span>
                                          {reclaimable > 0 ? (
                                            <span style={{ color: "#10b981", fontWeight: 700 }}>
                                              ⚡ Tiềm năng giải phóng: ~{formatSize(reclaimable)} ({reclaimPercent}%)
                                            </span>
                                          ) : (
                                            <span style={{ color: "var(--text-muted)" }}>
                                              Đĩa ảo đã tối ưu hóa tối đa
                                            </span>
                                          )}
                                        </div>

                                        {/* 2-segment visual bar */}
                                        <div
                                          style={{
                                            height: "8px",
                                            borderRadius: "4px",
                                            backgroundColor: "rgba(255, 255, 255, 0.08)",
                                            overflow: "hidden",
                                            display: "flex",
                                          }}
                                        >
                                          <div
                                            style={{
                                              width: `${usedPercent}%`,
                                              backgroundColor: branding.color,
                                              transition: "width 0.4s ease",
                                            }}
                                            title={`Thực dùng trong Linux: ${formatSize(usage.used_bytes)}`}
                                          />
                                          <div
                                            style={{
                                              width: `${reclaimPercent}%`,
                                              backgroundColor: "#10b981",
                                              opacity: 0.85,
                                              transition: "width 0.4s ease",
                                            }}
                                            title={`Dung lượng đệm có thể thu gọn: ${formatSize(reclaimable)}`}
                                          />
                                        </div>
                                      </div>
                                    ) : (
                                      <div
                                        style={{
                                          backgroundColor: "var(--bg-app)",
                                          padding: "8px 12px",
                                          borderRadius: "6px",
                                          display: "flex",
                                          justifyContent: "space-between",
                                          alignItems: "center",
                                          fontSize: "12px",
                                          color: "var(--text-muted)",
                                        }}
                                      >
                                        <span>💡 Chưa phân tích dung lượng bên trong. Nhấn <strong>Phân tích (df)</strong> để đo lượng rác có thể thu hồi.</span>
                                        <span style={{ fontSize: "11px", color: "var(--text-secondary)" }}>Chuẩn ext4</span>
                                      </div>
                                    )}
                                  </div>
                                )}

                                {/* VHDX Path Box */}
                                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                  <div
                                    style={{
                                      flex: 1,
                                      padding: "6px 10px",
                                      borderRadius: "6px",
                                      backgroundColor: "var(--bg-app)",
                                      border: "1px solid var(--border-subtle)",
                                      fontFamily: "monospace",
                                      fontSize: "11px",
                                      color: "var(--text-secondary)",
                                      overflow: "hidden",
                                      textOverflow: "ellipsis",
                                      whiteSpace: "nowrap",
                                    }}
                                    title={distro.vhdx_path}
                                  >
                                    📄 {distro.vhdx_path}
                                  </div>
                                  <button
                                    onClick={() => {
                                      navigator.clipboard.writeText(distro.vhdx_path);
                                      setToastMsg("📋 Đã sao chép đường dẫn tệp VHDX!");
                                    }}
                                    style={{
                                      padding: "6px 12px",
                                      fontSize: "11px",
                                      backgroundColor: "var(--bg-surface-hover)",
                                      color: "var(--text-secondary)",
                                      border: "1px solid var(--border-subtle)",
                                      borderRadius: "6px",
                                      cursor: "pointer",
                                      whiteSpace: "nowrap",
                                    }}
                                  >
                                    Copy Path
                                  </button>
                                </div>

                                {/* Trường hợp 1: Tệp VHDX không tồn tại trên đĩa (Bản ghi mồ côi) */}
                                {(!distro.vhdx_bytes || distro.vhdx_bytes === 0) && (
                                  <div
                                    style={{
                                      backgroundColor: "rgba(239, 68, 68, 0.08)",
                                      border: "1px solid rgba(239, 68, 68, 0.3)",
                                      borderRadius: "8px",
                                      padding: "12px 16px",
                                      display: "flex",
                                      gap: "12px",
                                      alignItems: "flex-start",
                                      fontSize: "12px",
                                    }}
                                  >
                                    <span style={{ fontSize: "20px" }}>⚠️</span>
                                    <div>
                                      <strong style={{ color: "#ef4444" }}>Không tìm thấy tệp đĩa ảo ext4.vhdx trên đĩa:</strong>
                                      <p style={{ margin: "4px 0 6px 0", color: "var(--text-secondary)", lineHeight: "1.5" }}>
                                        Bản phân phối <strong>{distro.name}</strong> là bản ghi mồ côi trong Windows Registry sau khi đã bị xóa hoặc di chuyển. Không thể khởi động để đo dung lượng hoặc thu gọn.
                                      </p>
                                      <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                                        💡 Để dọn dẹp bản ghi này khỏi danh sách Windows, mở PowerShell chạy lệnh: <code style={{ backgroundColor: "rgba(0,0,0,0.3)", padding: "2px 6px", borderRadius: "4px", color: "#f87171" }}>wsl --unregister {distro.name}</code>
                                      </span>
                                    </div>
                                  </div>
                                )}

                                {/* Trường hợp 2: Docker Desktop */}
                                {distro.is_docker && (
                                  <div
                                    style={{
                                      backgroundColor: "rgba(56, 189, 248, 0.08)",
                                      padding: "14px 16px",
                                      borderRadius: "8px",
                                      fontSize: "12px",
                                      color: "var(--text-secondary)",
                                      border: "1px solid rgba(56, 189, 248, 0.25)",
                                      display: "flex",
                                      flexDirection: "column",
                                      gap: "10px",
                                    }}
                                  >
                                    <div style={{ display: "flex", gap: "12px", alignItems: "flex-start" }}>
                                      <span style={{ fontSize: "20px" }}>🐳</span>
                                      <div style={{ flex: 1 }}>
                                        <strong style={{ color: "#38bdf8" }}>Bản phân phối do Docker Desktop quản trị:</strong>
                                        <p style={{ margin: "4px 0 6px 0", lineHeight: "1.5" }}>
                                          Đĩa ảo này chứa các container layers và volumes do Docker quản lý. Để tránh làm hỏng metadata của Docker, chuẩn an toàn S07 vô hiệu hóa thu gọn trực tiếp qua Diskpart.
                                        </p>
                                        <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                                          💡 Gợi ý dọn dẹp an toàn: Mở Docker Desktop (Settings → Resources → Clean data) hoặc chạy lệnh <code style={{ backgroundColor: "rgba(0,0,0,0.3)", padding: "2px 6px", borderRadius: "4px", color: "#38bdf8" }}>docker system prune -a</code>.
                                        </div>
                                      </div>
                                    </div>

                                    <div style={{ display: "flex", justifyContent: "flex-end" }}>
                                      <button
                                        onClick={() => handleWslAnalyze(distro)}
                                        disabled={isAnalyzing || wslCompacting}
                                        style={{
                                          padding: "6px 14px",
                                          fontSize: "12px",
                                          fontWeight: 600,
                                          backgroundColor: "rgba(56, 189, 248, 0.15)",
                                          color: "#38bdf8",
                                          border: "1px solid rgba(56, 189, 248, 0.4)",
                                          borderRadius: "6px",
                                          cursor: isAnalyzing || wslCompacting ? "not-allowed" : "pointer",
                                          display: "flex",
                                          alignItems: "center",
                                          gap: "6px",
                                        }}
                                      >
                                        <span>{isAnalyzing ? "⏳" : "🔍"}</span>
                                        <span>{isAnalyzing ? "Đang đo df Docker..." : "Đo dung lượng Docker (df)"}</span>
                                      </button>
                                    </div>
                                  </div>
                                )}

                                {/* Trường hợp 3: Sparse Disk */}
                                {!distro.is_docker && distro.sparse && (distro.vhdx_bytes > 0) && (
                                  <div
                                    style={{
                                      backgroundColor: "rgba(245, 158, 11, 0.08)",
                                      padding: "14px 16px",
                                      borderRadius: "8px",
                                      display: "flex",
                                      justifyContent: "space-between",
                                      alignItems: "center",
                                      flexWrap: "wrap",
                                      gap: "10px",
                                      border: "1px solid rgba(245, 158, 11, 0.25)",
                                    }}
                                  >
                                    <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                                      <span style={{ fontSize: "20px" }}>⚠️</span>
                                      <div>
                                        <div style={{ fontSize: "13px", fontWeight: 700, color: "#f59e0b" }}>
                                          Đĩa đang ở chế độ Sparse VHDX
                                        </div>
                                        <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                                          Windows tự động co giãn qua NTFS sparse. Diskpart compact không hỗ trợ đĩa sparse. Chuyển về đĩa thường để cho phép thu gọn triệt để.
                                        </div>
                                      </div>
                                    </div>
                                    <button
                                      onClick={() => setWslConvertConfirmDistro(distro)}
                                      disabled={wslConverting || wslCompacting}
                                      style={{
                                        padding: "8px 16px",
                                        fontSize: "12px",
                                        fontWeight: 700,
                                        backgroundColor: "#f59e0b",
                                        color: "#000",
                                        border: "none",
                                        borderRadius: "6px",
                                        cursor: wslConverting || wslCompacting ? "not-allowed" : "pointer",
                                      }}
                                    >
                                      {wslConverting ? "⏳ Đang chuyển..." : "Chuyển Về Đĩa Thường (set-sparse false)"}
                                    </button>
                                  </div>
                                )}

                                {/* Trường hợp 4: Regular Distro Actions (Khi có file VHDX tồn tại) */}
                                {!distro.is_docker && !distro.sparse && (distro.vhdx_bytes > 0) && (
                                  <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px", alignItems: "center", marginTop: "4px" }}>
                                    <button
                                      onClick={() => handleWslAnalyze(distro)}
                                      disabled={isAnalyzing || wslCompacting}
                                      style={{
                                        padding: "8px 16px",
                                        fontSize: "12px",
                                        fontWeight: 600,
                                        backgroundColor: "var(--bg-surface-hover)",
                                        color: "var(--text-primary)",
                                        border: "1px solid var(--border-default)",
                                        borderRadius: "6px",
                                        cursor: isAnalyzing || wslCompacting ? "not-allowed" : "pointer",
                                        display: "flex",
                                        alignItems: "center",
                                        gap: "6px",
                                      }}
                                    >
                                      <span>{isAnalyzing ? "⏳" : "🔍"}</span>
                                      <span>{isAnalyzing ? "Đang đo df..." : "Phân tích dung lượng (df)"}</span>
                                    </button>

                                    <button
                                      onClick={() => handleWslPlan(distro)}
                                      disabled={isPlanning || wslCompacting}
                                      style={{
                                        padding: "8px 20px",
                                        fontSize: "13px",
                                        fontWeight: 700,
                                        background: "linear-gradient(135deg, #3b82f6 0%, #1d4ed8 100%)",
                                        color: "#fff",
                                        border: "none",
                                        borderRadius: "6px",
                                        cursor: isPlanning || wslCompacting ? "not-allowed" : "pointer",
                                        display: "flex",
                                        alignItems: "center",
                                        gap: "8px",
                                        boxShadow: "0 2px 8px rgba(59, 130, 246, 0.3)",
                                      }}
                                    >
                                      <span>{isPlanning ? "⏳" : "⚡"}</span>
                                      <span>
                                        {isPlanning
                                          ? "Đang lập kế hoạch..."
                                          : reclaimable > 0
                                            ? `Lập kế hoạch & Thu gọn (~${formatSize(reclaimable)})`
                                            : "Lập kế hoạch & Thu gọn"}
                                      </span>
                                    </button>
                                  </div>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })()
              ) : activeCleanerPage === "startup" ? (
                /* STARTUP & READ-ONLY SERVICES VIEW (S08) */
                <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                  {/* Banner Header */}
                  <div
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      padding: "18px 24px",
                      borderRadius: "10px",
                      border: "1px solid var(--border-subtle)",
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      flexWrap: "wrap",
                      gap: "12px",
                    }}
                  >
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                        <h3 style={{ fontSize: "16px", fontWeight: 700 }}>
                          🚀 Quản Lý Khởi Động & Dịch Vụ Hệ Thống
                        </h3>
                        <span
                          style={{
                            fontSize: "11px",
                            padding: "2px 8px",
                            borderRadius: "12px",
                            fontWeight: 600,
                            backgroundColor: startupV2 ? "rgba(16, 185, 129, 0.15)" : "rgba(239, 68, 68, 0.15)",
                            color: startupV2 ? "#10b981" : "#ef4444",
                            border: `1px solid ${startupV2 ? "#10b981" : "#ef4444"}`,
                          }}
                        >
                          startup_v2: {startupV2 ? "BẬT" : "TẮT"}
                        </span>
                      </div>
                      <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "4px" }}>
                        Bật/tắt an toàn qua cơ chế Registry StartupApproved (không xóa mục Run). Bảo vệ nghiêm ngặt mục hệ thống (keep). Dịch vụ & tác vụ 100% chỉ-đọc.
                      </p>
                    </div>

                    {/* SubTabs Navigation */}
                    <div style={{ display: "flex", gap: "6px", backgroundColor: "var(--bg-app)", padding: "3px", borderRadius: "8px", border: "1px solid var(--border-subtle)" }}>
                      <button
                        onClick={() => {
                          setStartupSubTab("startup");
                          if (startupItems.length === 0) handleLoadStartupItems();
                        }}
                        style={{
                          padding: "6px 14px",
                          fontSize: "12px",
                          fontWeight: 600,
                          backgroundColor: startupSubTab === "startup" ? "var(--accent-primary)" : "transparent",
                          color: startupSubTab === "startup" ? "#fff" : "var(--text-secondary)",
                          border: "none",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        🚀 Ứng Dụng Khởi Động ({startupItems.length})
                      </button>
                      <button
                        onClick={() => {
                          setStartupSubTab("services");
                          if (services.length === 0) handleLoadServices();
                        }}
                        style={{
                          padding: "6px 14px",
                          fontSize: "12px",
                          fontWeight: 600,
                          backgroundColor: startupSubTab === "services" ? "var(--accent-primary)" : "transparent",
                          color: startupSubTab === "services" ? "#fff" : "var(--text-secondary)",
                          border: "none",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        ⚙️ Dịch Vụ Chỉ-Đọc ({services.length})
                      </button>
                      <button
                        onClick={() => {
                          setStartupSubTab("tasks");
                          if (tasks.length === 0) handleLoadTasks();
                        }}
                        style={{
                          padding: "6px 14px",
                          fontSize: "12px",
                          fontWeight: 600,
                          backgroundColor: startupSubTab === "tasks" ? "var(--accent-primary)" : "transparent",
                          color: startupSubTab === "tasks" ? "#fff" : "var(--text-secondary)",
                          border: "none",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        🕒 Tác Vụ Lập Lịch ({tasks.length})
                      </button>
                      <button
                        onClick={() => {
                          setStartupSubTab("history");
                          handleLoadStartupHistory();
                        }}
                        style={{
                          padding: "6px 14px",
                          fontSize: "12px",
                          fontWeight: 600,
                          backgroundColor: startupSubTab === "history" ? "var(--accent-primary)" : "transparent",
                          color: startupSubTab === "history" ? "#fff" : "var(--text-secondary)",
                          border: "none",
                          borderRadius: "6px",
                          cursor: "pointer",
                        }}
                      >
                        🔄 Lịch Sử Hoàn Tác ({startupHistoryList.length})
                      </button>
                    </div>
                  </div>

                  {/* TAB 1: ỨNG DỤNG KHỞI ĐỘNG */}
                  {startupSubTab === "startup" && (
                    <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                      {startupLoading ? (
                        <div style={{ textAlign: "center", padding: "40px", color: "var(--text-muted)" }}>
                          ⏳ Đang đọc danh sách mục khởi động từ Registry & Startup Folders...
                        </div>
                      ) : startupItems.length === 0 ? (
                        <div style={{ textAlign: "center", padding: "40px", backgroundColor: "var(--bg-surface)", borderRadius: "8px" }}>
                          Chưa có dữ liệu khởi động. Bấm "Làm Mới" ở trên để quét.
                        </div>
                      ) : (
                        (["safe", "tradeoff", "keep", "unknown"] as Recommendation[]).map((groupKey) => {
                          const groupItems = startupItems.filter((i) => i.recommendation === groupKey);
                          if (groupItems.length === 0) return null;

                          const groupMeta = {
                            safe: { title: "🟢 Khuyên Tắt (An toàn 100%)", desc: "Ứng dụng bên thứ ba (Spotify, Discord, Steam...), tắt giúp khởi động máy nhanh hơn, mở thủ công khi cần.", badgeBg: "rgba(16, 185, 129, 0.15)", badgeColor: "#10b981" },
                            tradeoff: { title: "🟡 Cần Cân Nhắc (Đánh đổi tiện ích)", desc: "Bộ gõ tiếng Việt, tệp đồng bộ đám mây (OneDrive, Dropbox...), tắt sẽ không tự động chạy lúc mở máy.", badgeBg: "rgba(245, 158, 11, 0.15)", badgeColor: "#f59e0b" },
                            keep: { title: "🔴 Giữ Lại Bắt Buộc (Hệ thống thiết yếu)", desc: "Bảo mật Windows, âm thanh phần cứng, bộ gõ hệ thống (SecurityHealth, ctfmon...). Tuyệt đối không được tắt.", badgeBg: "rgba(239, 68, 68, 0.15)", badgeColor: "#ef4444" },
                            unknown: { title: "⚪ Chưa Rõ (Chưa có trong Tri thức)", desc: "Ứng dụng chưa được định danh trong bảng tri thức KB. Khuyên người dùng tự kiểm tra đường dẫn trước khi tắt.", badgeBg: "rgba(156, 163, 175, 0.15)", badgeColor: "#9ca3af" },
                          }[groupKey];

                          return (
                            <div key={groupKey} style={{ backgroundColor: "var(--bg-surface)", padding: "16px 20px", borderRadius: "8px", border: "1px solid var(--border-subtle)" }}>
                              <div style={{ marginBottom: "12px" }}>
                                <h4 style={{ fontSize: "14px", fontWeight: 700, display: "flex", alignItems: "center", gap: "8px" }}>
                                  <span>{groupMeta.title}</span>
                                  <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: groupMeta.badgeBg, color: groupMeta.badgeColor, fontWeight: 600 }}>
                                    {groupItems.length} mục
                                  </span>
                                </h4>
                                <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                                  {groupMeta.desc}
                                </p>
                              </div>

                              <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                                {groupItems.map((item) => {
                                  const isEnabled = item.state === "enabled";
                                  const isToggling = startupToggling[item.id];
                                  const isKeep = item.recommendation === "keep";
                                  const cannotToggle = !item.can_toggle || item.state === "unknown";

                                  return (
                                    <div
                                      key={item.id}
                                      style={{
                                        backgroundColor: "var(--bg-app)",
                                        padding: "12px 16px",
                                        borderRadius: "6px",
                                        display: "flex",
                                        justifyContent: "space-between",
                                        alignItems: "center",
                                        border: "1px solid var(--border-subtle)",
                                        gap: "12px",
                                      }}
                                    >
                                      <div style={{ flex: 1, minWidth: 0 }}>
                                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                          <strong style={{ fontSize: "13px" }}>{item.name}</strong>
                                          <span style={{ fontSize: "11px", padding: "1px 6px", borderRadius: "4px", backgroundColor: "rgba(255, 255, 255, 0.08)", color: "var(--text-secondary)" }}>
                                            {item.scope_display}
                                          </span>
                                          {item.publisher && (
                                            <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                                              🏢 {item.publisher}
                                            </span>
                                          )}
                                          {!item.file_exists && (
                                            <span style={{ fontSize: "10px", color: "#ef4444", fontWeight: 600 }}>
                                              (Tệp không tồn tại)
                                            </span>
                                          )}
                                        </div>

                                        <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "4px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }} title={item.command}>
                                          <code>{item.command}</code>
                                        </div>

                                        <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "4px" }}>
                                          💡 {item.reason}
                                        </div>
                                      </div>

                                      {/* Cột Công Tắc Bật / Tắt */}
                                      <div style={{ display: "flex", alignItems: "center", gap: "10px", flexShrink: 0 }}>
                                        {isKeep && isEnabled ? (
                                          <span style={{ fontSize: "11px", padding: "4px 10px", borderRadius: "4px", backgroundColor: "rgba(239, 68, 68, 0.15)", color: "#ef4444", fontWeight: 600, border: "1px solid #ef4444" }}>
                                            🔒 Giữ lại bắt buộc
                                          </span>
                                        ) : cannotToggle ? (
                                          <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                                            ⚠️ Không hỗ trợ đổi
                                          </span>
                                        ) : (
                                          <button
                                            onClick={() => handleToggleStartup(item)}
                                            disabled={isToggling}
                                            style={{
                                              padding: "6px 14px",
                                              fontSize: "12px",
                                              fontWeight: 600,
                                              backgroundColor: isEnabled ? "#10b981" : "rgba(255, 255, 255, 0.1)",
                                              color: isEnabled ? "#fff" : "var(--text-secondary)",
                                              border: `1px solid ${isEnabled ? "#10b981" : "var(--border-default)"}`,
                                              borderRadius: "20px",
                                              cursor: isToggling ? "not-allowed" : "pointer",
                                              display: "flex",
                                              alignItems: "center",
                                              gap: "6px",
                                              transition: "all 0.15s ease",
                                            }}
                                            title={isEnabled ? "Nhấn để tắt khởi động" : "Nhấn để bật khởi động"}
                                          >
                                            <span>{isToggling ? "⏳" : isEnabled ? "● Đang Bật" : "○ Đã Tắt"}</span>
                                          </button>
                                        )}
                                      </div>
                                    </div>
                                  );
                                })}
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  )}

                  {/* TAB 2: DỊCH VỤ HỆ THỐNG CHỈ-ĐỌC */}
                  {startupSubTab === "services" && (
                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px 20px", borderRadius: "8px", border: "1px solid var(--border-subtle)", display: "flex", flexDirection: "column", gap: "14px" }}>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "10px" }}>
                        <div>
                          <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: "rgba(59, 130, 246, 0.15)", color: "#3b82f6", fontWeight: 600, border: "1px solid #3b82f6" }}>
                            🛡️ Chế độ 100% Chỉ-Đọc (Zero Mutation)
                          </span>
                          <span style={{ fontSize: "12px", color: "var(--text-secondary)", marginLeft: "8px" }}>
                            Liệt kê để rà soát dịch vụ hệ thống; tuyệt đối không can thiệp hay sửa đổi.
                          </span>
                        </div>

                        <div style={{ display: "flex", gap: "8px" }}>
                          <input
                            type="text"
                            placeholder="Tìm kiếm dịch vụ..."
                            value={servicesSearch}
                            onChange={(e) => setServicesSearch(e.target.value)}
                            style={{ padding: "6px 12px", fontSize: "12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-app)", color: "var(--text-primary)" }}
                          />
                          {(["all", "third_party", "microsoft"] as const).map((filterKey) => (
                            <button
                              key={filterKey}
                              onClick={() => setServicesFilter(filterKey)}
                              style={{
                                padding: "6px 12px",
                                fontSize: "12px",
                                fontWeight: servicesFilter === filterKey ? 600 : 400,
                                backgroundColor: servicesFilter === filterKey ? "var(--accent-primary)" : "transparent",
                                color: servicesFilter === filterKey ? "#fff" : "var(--text-secondary)",
                                border: "1px solid var(--border-subtle)",
                                borderRadius: "6px",
                                cursor: "pointer",
                              }}
                            >
                              {filterKey === "all" ? "Tất cả" : filterKey === "third_party" ? "Bên thứ ba" : "Microsoft"}
                            </button>
                          ))}
                        </div>
                      </div>

                      {servicesLoading ? (
                        <div style={{ textAlign: "center", padding: "30px", color: "var(--text-muted)" }}>
                          ⏳ Đang truy vấn Service Control Manager & Registry...
                        </div>
                      ) : (
                        <div style={{ maxHeight: "500px", overflowY: "auto", display: "flex", flexDirection: "column", gap: "6px" }}>
                          {services
                            .filter((s) => {
                              if (servicesFilter === "third_party" && s.is_microsoft) return false;
                              if (servicesFilter === "microsoft" && !s.is_microsoft) return false;
                              if (servicesSearch) {
                                const q = servicesSearch.toLowerCase();
                                return s.service_name.toLowerCase().includes(q) || s.display_name.toLowerCase().includes(q);
                              }
                              return true;
                            })
                            .map((svc) => (
                              <div
                                key={svc.service_name}
                                style={{
                                  padding: "8px 12px",
                                  backgroundColor: "var(--bg-app)",
                                  borderRadius: "4px",
                                  border: "1px solid var(--border-subtle)",
                                  display: "flex",
                                  justifyContent: "space-between",
                                  alignItems: "center",
                                  fontSize: "12px",
                                  gap: "8px",
                                }}
                              >
                                <div style={{ minWidth: 0, flex: 1 }}>
                                  <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                    <strong>{svc.display_name || svc.service_name}</strong>
                                    <span style={{ fontSize: "10px", color: "var(--text-muted)", fontFamily: "monospace" }}>({svc.service_name})</span>
                                    {svc.is_microsoft ? (
                                      <span style={{ fontSize: "10px", padding: "1px 6px", borderRadius: "8px", backgroundColor: "rgba(59, 130, 246, 0.1)", color: "#3b82f6" }}>Microsoft</span>
                                    ) : (
                                      <span style={{ fontSize: "10px", padding: "1px 6px", borderRadius: "8px", backgroundColor: "rgba(245, 158, 11, 0.1)", color: "#f59e0b" }}>Bên thứ ba</span>
                                    )}
                                  </div>
                                  {svc.binary_path && (
                                    <div style={{ fontSize: "11px", color: "var(--text-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", marginTop: "2px" }}>
                                      <code>{svc.binary_path}</code>
                                    </div>
                                  )}
                                </div>
                                <div style={{ display: "flex", alignItems: "center", gap: "8px", flexShrink: 0 }}>
                                  <span style={{ fontSize: "11px", color: "var(--text-secondary)" }}>Khởi động: {svc.start_type}</span>
                                  <span
                                    style={{
                                      fontSize: "11px",
                                      padding: "2px 8px",
                                      borderRadius: "10px",
                                      fontWeight: 600,
                                      backgroundColor: svc.status === "running" ? "rgba(16, 185, 129, 0.15)" : "rgba(156, 163, 175, 0.15)",
                                      color: svc.status === "running" ? "#10b981" : "#9ca3af",
                                    }}
                                  >
                                    {svc.status === "running" ? "Đang chạy" : svc.status === "stopped" ? "Đã dừng" : svc.status}
                                  </span>
                                </div>
                              </div>
                            ))}
                        </div>
                      )}
                    </div>
                  )}

                  {/* TAB 3: TÁC VỤ LẬP LỊCH CHỈ-ĐỌC */}
                  {startupSubTab === "tasks" && (
                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px 20px", borderRadius: "8px", border: "1px solid var(--border-subtle)", display: "flex", flexDirection: "column", gap: "14px" }}>
                      <div>
                        <span style={{ fontSize: "11px", padding: "2px 8px", borderRadius: "10px", backgroundColor: "rgba(59, 130, 246, 0.15)", color: "#3b82f6", fontWeight: 600, border: "1px solid #3b82f6" }}>
                          🛡️ Chế độ 100% Chỉ-Đọc (Logon & Startup Triggers)
                        </span>
                        <span style={{ fontSize: "12px", color: "var(--text-secondary)", marginLeft: "8px" }}>
                          Các tác vụ kích hoạt khi đăng nhập người dùng hoặc bật máy.
                        </span>
                      </div>

                      {tasksLoading ? (
                        <div style={{ textAlign: "center", padding: "30px", color: "var(--text-muted)" }}>
                          ⏳ Đang đọc tác vụ lập lịch từ schtasks.exe...
                        </div>
                      ) : tasks.length === 0 ? (
                        <div style={{ textAlign: "center", padding: "30px", color: "var(--text-muted)" }}>
                          Không có tác vụ lập lịch khởi động nào hoặc môi trường giới hạn truy vấn Task Scheduler.
                        </div>
                      ) : (
                        <div style={{ maxHeight: "500px", overflowY: "auto", display: "flex", flexDirection: "column", gap: "8px" }}>
                          {tasks.map((task, idx) => (
                            <div key={idx} style={{ padding: "10px 14px", backgroundColor: "var(--bg-app)", borderRadius: "6px", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center", fontSize: "12px" }}>
                              <div style={{ minWidth: 0, flex: 1 }}>
                                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                  <strong>{task.task_name}</strong>
                                  <span style={{ fontSize: "11px", padding: "1px 6px", borderRadius: "4px", backgroundColor: task.enabled ? "rgba(16, 185, 129, 0.15)" : "rgba(239, 68, 68, 0.15)", color: task.enabled ? "#10b981" : "#ef4444" }}>
                                    {task.enabled ? "Đang bật" : "Đã tắt"}
                                  </span>
                                </div>
                                <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>{task.task_path}</div>
                                {task.actions.length > 0 && (
                                  <div style={{ fontSize: "11px", color: "var(--text-secondary)", marginTop: "2px" }}>
                                    Lệnh: <code>{task.actions.join("; ")}</code>
                                  </div>
                                )}
                              </div>
                              <div style={{ flexShrink: 0, fontSize: "11px", color: "var(--text-secondary)" }}>
                                {task.triggers.join(", ")}
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {/* TAB 4: LỊCH SỬ HOÀN TÁC */}
                  {startupSubTab === "history" && (
                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px 20px", borderRadius: "8px", border: "1px solid var(--border-subtle)", display: "flex", flexDirection: "column", gap: "14px" }}>
                      <div>
                        <h4 style={{ fontSize: "14px", fontWeight: 700 }}>Nhật Ký Thao Tác StartupApproved</h4>
                        <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                          Mọi thao tác bật/tắt đều lưu lại bản ghi nhị phân cũ (old_bytes) để cho phép hoàn tác chuẩn xác 100%.
                        </p>
                      </div>

                      {historyLoading ? (
                        <div style={{ textAlign: "center", padding: "30px", color: "var(--text-muted)" }}>
                          ⏳ Đang đọc startup-history.json...
                        </div>
                      ) : startupHistoryList.length === 0 ? (
                        <div style={{ textAlign: "center", padding: "30px", color: "var(--text-muted)" }}>
                          Chưa có lịch sử thay đổi nào được ghi nhận.
                        </div>
                      ) : (
                        <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                          {startupHistoryList.map((rec) => {
                            const isUndoing = undoingChange[rec.change_id];
                            return (
                              <div
                                key={rec.change_id}
                                style={{
                                  padding: "10px 14px",
                                  backgroundColor: "var(--bg-app)",
                                  borderRadius: "6px",
                                  border: "1px solid var(--border-subtle)",
                                  display: "flex",
                                  justifyContent: "space-between",
                                  alignItems: "center",
                                  fontSize: "12px",
                                }}
                              >
                                <div>
                                  <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                    <strong>{rec.item_name}</strong>
                                    <span style={{ fontSize: "11px", padding: "1px 6px", borderRadius: "4px", backgroundColor: rec.action === "enable" ? "rgba(16, 185, 129, 0.15)" : "rgba(239, 68, 68, 0.15)", color: rec.action === "enable" ? "#10b981" : "#ef4444" }}>
                                      {rec.action === "enable" ? "Đã bật" : "Đã tắt"}
                                    </span>
                                    {rec.reverted && (
                                      <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>(Đã hoàn tác)</span>
                                    )}
                                  </div>
                                  <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>
                                    Mã: {rec.change_id} | Thời gian: {rec.timestamp}
                                  </div>
                                </div>

                                <div>
                                  {!rec.reverted ? (
                                    <button
                                      onClick={() => handleUndoStartupChange(rec.change_id)}
                                      disabled={isUndoing}
                                      style={{
                                        padding: "4px 12px",
                                        fontSize: "12px",
                                        fontWeight: 600,
                                        backgroundColor: "var(--accent-primary)",
                                        color: "#fff",
                                        border: "none",
                                        borderRadius: "4px",
                                        cursor: isUndoing ? "not-allowed" : "pointer",
                                      }}
                                    >
                                      {isUndoing ? "⏳ Đang hoàn tác..." : "🔄 Hoàn Tác"}
                                    </button>
                                  ) : (
                                    <span style={{ fontSize: "12px", color: "var(--text-muted)" }}>✓ Hoàn tất</span>
                                  )}
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  )}
                </div>
                        ) : activeCleanerPage === "history" ? (
                          /* HISTORY & AUDIT RECEIPTS / QUARANTINE VAULT VIEW */
                          <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                            <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px 24px", borderRadius: "10px", border: "1px solid var(--border-subtle)", display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                              <div>
                                <h3 style={{ fontSize: "15px", fontWeight: 700 }}>Trung Tâm Lịch Sử & Kho Cách Ly Hoàn Tác</h3>
                                <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                                  Quản lý an toàn các lô tệp đã chuyển vào Kho cách ly ($MyOffice.Quarantine) và sổ biên lai dọn dẹp.
                                </p>
                              </div>
                              <div style={{ display: "flex", gap: "8px" }}>
                                <div style={{ display: "flex", backgroundColor: "var(--bg-app)", padding: "2px", borderRadius: "6px", border: "1px solid var(--border-subtle)" }}>
                                  <button
                                    onClick={() => setHistoryTab("vault")}
                                    style={{
                                      padding: "6px 14px",
                                      fontSize: "12px",
                                      fontWeight: 600,
                                      backgroundColor: historyTab === "vault" ? "var(--accent-primary)" : "transparent",
                                      color: historyTab === "vault" ? "#fff" : "var(--text-secondary)",
                                      border: "none",
                                      borderRadius: "4px",
                                      cursor: "pointer",
                                    }}
                                  >
                                    🛡️ Kho Cách Ly ({vaultBatches.length})
                                  </button>
                                  <button
                                    onClick={() => setHistoryTab("receipts")}
                                    style={{
                                      padding: "6px 14px",
                                      fontSize: "12px",
                                      fontWeight: 600,
                                      backgroundColor: historyTab === "receipts" ? "var(--accent-primary)" : "transparent",
                                      color: historyTab === "receipts" ? "#fff" : "var(--text-secondary)",
                                      border: "none",
                                      borderRadius: "4px",
                                      cursor: "pointer",
                                    }}
                                  >
                                    📋 Biên Lai Thùng Rác ({auditHistory.length})
                                  </button>
                                  <button
                                    onClick={() => {
                                      setHistoryTab("timeline");
                                      void invoke<SnapshotRecord[]>("get_snapshot_history", { drive: "C:\\" })
                                        .then(setSnapshots)
                                        .catch(() => {});
                                    }}
                                    style={{
                                      padding: "6px 14px",
                                      fontSize: "12px",
                                      fontWeight: 600,
                                      backgroundColor: historyTab === "timeline" ? "var(--accent-primary)" : "transparent",
                                      color: historyTab === "timeline" ? "#fff" : "var(--text-secondary)",
                                      border: "none",
                                      borderRadius: "4px",
                                      cursor: "pointer",
                                    }}
                                  >
                                    ⏳ Biến Động Dung Lượng ({snapshots.length})
                                  </button>
                                </div>
                                <button
                                  onClick={handleLoadHistory}
                                  disabled={loading}
                                  style={{ padding: "8px 18px", fontSize: "13px", fontWeight: 600, backgroundColor: "var(--accent-primary)", color: "#fff", border: "none", borderRadius: "6px", cursor: "pointer" }}
                                >
                                  Làm Mới
                                </button>
                              </div>
                            </div>

                              {historyTab === "vault" ? (() => {
                                const purgeableBatches = vaultBatches.filter((b) => b.state !== "purged" && b.state !== "restored");
                                const totalReclaimable = purgeableBatches.reduce((sum, b) => sum + (b.totals.bytes_reclaimable_on_purge || b.totals.bytes_moved), 0);
                                const selectedPurgeBytes = purgeableBatches
                                  .filter((b) => selectedVaultBatchIds.has(b.batch_id))
                                  .reduce((sum, b) => sum + (b.totals.bytes_reclaimable_on_purge || b.totals.bytes_moved), 0);

                                return (
                                  <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
                                    {/* Giải thích vị trí Kho & Thanh điều khiển xóa vĩnh viễn */}
                                    <div
                                      style={{
                                        backgroundColor: "rgba(59, 130, 246, 0.08)",
                                        border: "1px solid rgba(59, 130, 246, 0.25)",
                                        borderRadius: "10px",
                                        padding: "14px 18px",
                                        display: "flex",
                                        flexWrap: "wrap",
                                        justifyContent: "space-between",
                                        alignItems: "center",
                                        gap: "12px",
                                      }}
                                    >
                                      <div style={{ fontSize: "12.5px", color: "var(--text-secondary)", lineHeight: 1.5, flex: 1, minWidth: "280px" }}>
                                        <div>
                                          📍 <strong>Vị trí Kho cách ly:</strong> Thư mục ẩn <code>&lt;Ổ đĩa&gt;:\$MyOffice.Quarantine\&lt;batch_id&gt;\</code> (hoặc <code>%LOCALAPPDATA%\MyOffice\vault\</code> nếu ổ C: không cho ghi gốc).
                                        </div>
                                        <div>
                                          💡 Khi chuyển vào Kho cách ly, tệp chỉ được đổi tên tức thời để bạn có thể <strong>Hoàn tác</strong> — dung lượng ổ đĩa chỉ thực sự tăng lên sau khi bạn duyệt và bấm <strong>Xóa Vĩnh Viễn</strong>.
                                        </div>
                                      </div>
                                      <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
                                        <div style={{ textAlign: "right" }}>
                                          <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Đang chờ trong kho ({purgeableBatches.length} lô)</div>
                                          <div style={{ fontSize: "15px", fontWeight: 700, color: "#10b981" }}>{formatSize(totalReclaimable)}</div>
                                        </div>
                                        <button
                                          onClick={() => setConfirmPurgeBatchIds(Array.from(selectedVaultBatchIds))}
                                          disabled={selectedVaultBatchIds.size === 0 || loading}
                                          style={{
                                            padding: "8px 16px",
                                            fontSize: "12.5px",
                                            fontWeight: 600,
                                            borderRadius: "6px",
                                            border: "none",
                                            backgroundColor: selectedVaultBatchIds.size === 0 || loading ? "var(--border-default)" : "#ef4444",
                                            color: "#fff",
                                            cursor: selectedVaultBatchIds.size === 0 || loading ? "not-allowed" : "pointer",
                                            whiteSpace: "nowrap",
                                          }}
                                        >
                                          🗑️ Xóa Vĩnh Viễn Đã Chọn ({selectedVaultBatchIds.size} lô · {formatSize(selectedPurgeBytes)})
                                        </button>
                                      </div>
                                    </div>

                                    {purgeableBatches.length > 0 && (
                                      <div style={{ display: "flex", alignItems: "center", gap: "10px", padding: "4px 6px" }}>
                                        <label style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "12.5px", fontWeight: 600, cursor: "pointer" }}>
                                          <input
                                            type="checkbox"
                                                  checked={purgeableBatches.length > 0 && purgeableBatches.every((b) => selectedVaultBatchIds.has(b.batch_id))}
                                                  onChange={(e) => {
                                                    if (e.target.checked) {
                                                      setSelectedVaultBatchIds(new Set(purgeableBatches.map((b) => b.batch_id)));
                                                    } else {
                                                      setSelectedVaultBatchIds(new Set());
                                                    }
                                                  }}
                                                />
                                                <span>Chọn tất cả các lô đang chờ xóa ({purgeableBatches.length})</span>
                                              </label>
                                            </div>
                                        )
                                      }

                      {
                                          vaultBatches.length === 0 ? (
                                            <div style={{ padding: "50px", textAlign: "center", color: "var(--text-muted)", fontSize: "13px", backgroundColor: "var(--bg-surface)", borderRadius: "10px" }}>
                                              Chưa có lô tệp nào trong Kho cách ly trên các ổ đĩa.
                                            </div>
                                          ) : (
                                            <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                              {vaultBatches.map((b) => {
                                                const canAct = b.state !== "purged" && b.state !== "restored";
                                                const isExpanded = expandedVaultBatchId === b.batch_id;
                                                const items = vaultBatchItems[b.batch_id] ?? [];
                                                return (
                                                  <div
                                                    key={b.batch_id}
                                                    style={{
                                                      backgroundColor: "var(--bg-surface)",
                                                      borderRadius: "10px",
                                                      border: "1px solid var(--border-subtle)",
                                                      overflow: "hidden",
                                                    }}
                                                  >
                                                    <div
                                                      style={{
                                                        padding: "14px 18px",
                                                        display: "flex",
                                                        justifyContent: "space-between",
                                                        alignItems: "center",
                                                        gap: "12px",
                                                      }}
                                                    >
                                                      <div style={{ display: "flex", alignItems: "flex-start", gap: "12px", flex: 1, minWidth: 0 }}>
                                                        <input
                                                          type="checkbox"
                                                          disabled={!canAct}
                                                          checked={selectedVaultBatchIds.has(b.batch_id)}
                                                          onChange={(e) => {
                                                            setSelectedVaultBatchIds((prev) => {
                                                              const next = new Set(prev);
                                                              if (e.target.checked) next.add(b.batch_id);
                                                              else next.delete(b.batch_id);
                                                              return next;
                                                            });
                                                          }}
                                                          style={{ marginTop: "4px" }}
                                                        />
                                                        <div style={{ flex: 1, minWidth: 0 }}>
                                                                  <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                                                    <span style={{ fontWeight: 700, fontSize: "13px", color: "var(--accent-primary)" }}>{b.batch_id}</span>
                                                                    <span style={{ fontSize: "10px", padding: "2px 6px", borderRadius: "4px", backgroundColor: "var(--bg-app)", color: "var(--text-muted)" }}>
                                                                      {b.volume_key} • {b.kind}
                                                                    </span>
                                                                    <span
                                                                      style={{
                                                                        fontSize: "10px",
                                                                        padding: "2px 6px",
                                                                        borderRadius: "4px",
                                                                        backgroundColor: b.state === "complete" ? "rgba(46, 204, 113, 0.15)" : b.state === "restored" ? "rgba(52, 152, 219, 0.15)" : "rgba(231, 76, 60, 0.15)",
                                                                        color: b.state === "complete" ? "var(--success)" : b.state === "restored" ? "#3498db" : "var(--danger)",
                                                                        fontWeight: 600,
                                                                      }}
                                                                    >
                                                                      {b.state === "complete" ? "Đang cách ly" : b.state === "restored" ? "Đã khôi phục" : b.state === "purged" ? "Đã xóa vĩnh viễn" : b.state}
                                                                    </span>
                                                                    {b.acl_hardened ? (
                                                                      <span style={{ fontSize: "10px", color: "var(--success)" }}>🔒 ACL An Toàn</span>
                                                                    ) : (
                                                                      <span style={{ fontSize: "10px", color: "var(--warning)" }}>⚠️ Quyền Mặc Định</span>
                                                                    )}
                                                                  </div>
                                                                  <div style={{ fontSize: "11.5px", color: "var(--text-muted)", marginTop: "4px" }}>
                                                                    Thời gian: {new Date(b.created_at * 1000).toLocaleString("vi-VN")} | {b.totals.items} mục ({b.totals.files} tệp, {b.totals.dirs} thư mục) | Dung lượng: <strong>{formatSize(b.totals.bytes_moved)}</strong>
                                                                  </div>
                                                                  {b.vault_path && (
                                                                    <div
                                                                      onContextMenu={(e) => openPathContextMenu(e, b.vault_path!, "folder")}
                                                                      title="Chuột phải để sao chép đường dẫn kho cách ly"
                                                                      style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px", fontFamily: "monospace", wordBreak: "break-all" }}
                                                                    >
                                                                      📁 {b.vault_path}
                                                                    </div>
                                                                  )}
                                                                </div>
                                                              </div>

                                                              <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                                                <button
                                                                  onClick={() => void handleToggleExpandVaultBatch(b.batch_id)}
                                                                  style={{
                                                                    padding: "6px 12px",
                                                                    fontSize: "12px",
                                                                    fontWeight: 600,
                                                                    backgroundColor: isExpanded ? "var(--accent-primary)" : "var(--bg-surface-hover)",
                                                                    color: isExpanded ? "#fff" : "var(--text-primary)",
                                                                    border: "1px solid var(--border-subtle)",
                                                                    borderRadius: "6px",
                                                                    cursor: "pointer",
                                                                  }}
                                                                >
                                                                  {isExpanded ? "🔼 Ẩn chi tiết" : `👁️ Rà soát (${b.totals.items})`}
                                                                </button>
                                                                    {canAct && (
                                                                      <>
                                                                        <button
                                                                          onClick={() => void handleUndoBatch(b.batch_id)}
                                                                          disabled={loading}
                                                                          style={{
                                                                            padding: "6px 12px",
                                                                            fontSize: "12px",
                                                                            fontWeight: 600,
                                                                            backgroundColor: "var(--bg-surface-hover)",
                                                                            color: "var(--accent-primary)",
                                                                            border: "1px solid var(--accent-primary)",
                                                                            borderRadius: "6px",
                                                                            cursor: "pointer",
                                                                          }}
                                                                        >
                                                                          ↩️ Hoàn Tác
                                                                        </button>
                                                                        <button
                                                                          onClick={() => setConfirmPurgeBatchIds([b.batch_id])}
                                                                          disabled={loading}
                                                                          style={{
                                                                            padding: "6px 12px",
                                                                            fontSize: "12px",
                                                                            fontWeight: 600,
                                                                            backgroundColor: "var(--bg-surface-hover)",
                                                                            color: "var(--danger)",
                                                                            border: "1px solid var(--danger)",
                                                                            borderRadius: "6px",
                                                                            cursor: "pointer",
                                                                          }}
                                                                        >
                                                                          🗑️ Xóa Vĩnh Viễn
                                                                        </button>
                                                                      </>
                                                                    )}
                                                                  </div>
                                                                </div>

                                                                {isExpanded && (
                                                                  <div style={{ borderTop: "1px solid var(--border-subtle)", backgroundColor: "var(--bg-app)", padding: "12px 18px" }}>
                                                                    {loadingVaultItems && items.length === 0 ? (
                                                                      <div style={{ fontSize: "12px", color: "var(--text-muted)" }}>⏳ Đang tải danh sách tệp/thư mục trong lô...</div>
                                                                    ) : items.length === 0 ? (
                                                                      <div style={{ fontSize: "12px", color: "var(--text-muted)" }}>Không có mục nào trong manifest.</div>
                                                                    ) : (
                                                                      <div style={{ display: "flex", flexDirection: "column", gap: "6px", maxHeight: "320px", overflowY: "auto" }}>
                                                                        {items.map((it) => (
                                                                          <div
                                                                            key={it.seq}
                                                                            onContextMenu={(e) => openPathContextMenu(e, it.original_path, it.is_dir ? "folder" : "file")}
                                                                            title="Chuột phải để sao chép đường dẫn gốc"
                                                                            style={{
                                                                              display: "flex",
                                                                              justifyContent: "space-between",
                                                                              alignItems: "center",
                                                                              gap: "10px",
                                                                              padding: "8px 10px",
                                                                              borderRadius: "6px",
                                                                              backgroundColor: "var(--bg-surface)",
                                                                              border: "1px solid var(--border-subtle)",
                                                                              fontSize: "12px",
                                                                            }}
                                                                          >
                                                                            <div style={{ flex: 1, minWidth: 0 }}>
                                                                              <div style={{ fontFamily: "monospace", wordBreak: "break-all", color: "var(--text-primary)" }}>
                                                                                {it.is_dir ? "📁" : "📄"} {it.original_path}
                                                                              </div>
                                                                              <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>
                                                                                {formatSize(it.size_bytes)} • {it.file_count} tệp • Trạng thái:{" "}
                                                                                <strong>
                                                                                  {it.status === "moved" ? "Đang cách ly" : it.status === "restored" ? "Đã khôi phục" : it.status === "purged" ? "Đã xóa vĩnh viễn" : it.status}
                                                                                </strong>
                                                                              </div>
                                                                            </div>
                                                                            {it.status === "moved" && (
                                                                              <button
                                                                                onClick={() => void handleUndoBatch(b.batch_id, [it.seq])}
                                                                                disabled={loading}
                                                                                style={{
                                                                                  padding: "4px 10px",
                                                                                  fontSize: "11px",
                                                                                  fontWeight: 600,
                                                                                  borderRadius: "4px",
                                                                                  border: "1px solid var(--accent-primary)",
                                                                                  backgroundColor: "transparent",
                                                                                  color: "var(--accent-primary)",
                                                                                  cursor: "pointer",
                                                                                  whiteSpace: "nowrap",
                                                                                }}
                                                                              >
                                                                                ↩️ Khôi phục mục này
                                                                              </button>
                                                                            )}
                                                                          </div>
                                                                        ))}
                                                                      </div>
                                                                    )}
                                                                  </div>
                                                                )}
                                                            </div>
                                                            );
                          })}
                                                          </div>
                      )}

                                                          {confirmPurgeBatchIds && (
                                                            <div
                                                              style={{
                                                                position: "fixed",
                                                                inset: 0,
                                                                backgroundColor: "rgba(0, 0, 0, 0.65)",
                                                                display: "flex",
                                                                alignItems: "center",
                                                                justifyContent: "center",
                                                                zIndex: 9999,
                                                                padding: "20px",
                                                              }}
                                                            >
                                                              <div
                                                                style={{
                                                                  backgroundColor: "var(--bg-surface)",
                                                                  border: "1px solid var(--border-default)",
                                                                  borderRadius: "12px",
                                                                  padding: "22px 24px",
                                                                  maxWidth: "480px",
                                                                  width: "100%",
                                                                  display: "flex",
                                                                  flexDirection: "column",
                                                                  gap: "12px",
                                                                }}
                                                              >
                                                                <h3 style={{ fontSize: "16px", fontWeight: 700, margin: 0, color: "#ef4444" }}>
                                                                  🗑️ Xác nhận Xóa Vĩnh Viễn Kho Cách Ly
                                                                </h3>
                                                                <p style={{ fontSize: "13px", color: "var(--text-secondary)", margin: 0, lineHeight: 1.5 }}>
                                                                  Bạn sắp xóa vĩnh viễn <strong>{confirmPurgeBatchIds.length}</strong> lô trong Kho cách ly.
                                                                  Dung lượng ổ đĩa sẽ được giải phóng ngay lập tức và <strong>KHÔNG THỂ hoàn tác</strong> sau bước này.
                                                                </p>
                                                                <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px", marginTop: "6px" }}>
                                                                  <button
                                                                    onClick={() => setConfirmPurgeBatchIds(null)}
                                                                    style={{
                                                                      padding: "8px 16px",
                                                                      fontSize: "12.5px",
                                                                      borderRadius: "6px",
                                                                      border: "1px solid var(--border-subtle)",
                                                                      backgroundColor: "var(--bg-elevated)",
                                                                      color: "var(--text-primary)",
                                                                      cursor: "pointer",
                                                                    }}
                                                                  >
                                                                    Hủy
                                                                  </button>
                                                                  <button
                                                                    onClick={() => void handleConfirmPurgeBatches()}
                                                                    style={{
                                                                      padding: "8px 16px",
                                                                      fontSize: "12.5px",
                                                                      fontWeight: 600,
                                                                      borderRadius: "6px",
                                                                      border: "none",
                                                                      backgroundColor: "#ef4444",
                                                                      color: "#fff",
                                                                      cursor: "pointer",
                                                                    }}
                                                                  >
                                                                    Xác nhận xóa vĩnh viễn
                                                                  </button>
                                                                </div>
                                                              </div>
                                                            </div>
                                                          )}
                                                        </div>
                                                        );
                })() : historyTab === "timeline" ? (
                  <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
                    <div
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderRadius: "10px",
                        border: "1px solid var(--border-subtle)",
                        padding: "14px 18px",
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "center",
                        gap: "12px",
                      }}
                    >
                      <div>
                        <div style={{ fontSize: "13.5px", fontWeight: 700 }}>⏳ Biến Động Dung Lượng Ổ Đĩa C:\ (SQLite WAL)</div>
                        <div style={{ fontSize: "12px", color: "var(--text-secondary)", marginTop: "2px" }}>
                          Lưu mốc dung lượng đã dùng / còn trống theo thời gian để theo dõi xu hướng đầy đĩa.
                        </div>
                      </div>
                      <button
                        onClick={() => void handleTakeSnapshot()}
                        disabled={loading}
                        style={{
                          padding: "8px 14px",
                          fontSize: "12.5px",
                          fontWeight: 600,
                          borderRadius: "6px",
                          border: "none",
                          backgroundColor: "var(--accent-primary)",
                          color: "#fff",
                          cursor: loading ? "not-allowed" : "pointer",
                          whiteSpace: "nowrap",
                        }}
                      >
                        📸 Chụp Mốc Dung Lượng Ngay
                      </button>
                    </div>
                    {snapshots.length === 0 ? (
                      <div style={{ padding: "50px", textAlign: "center", color: "var(--text-muted)", fontSize: "13px", backgroundColor: "var(--bg-surface)", borderRadius: "10px" }}>
                        Chưa có mốc snapshot nào. Bấm "Chụp Mốc Dung Lượng Ngay" để ghi nhận trạng thái hiện tại.
                      </div>
                    ) : (
                      <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        {snapshots.map((snap) => (
                          <div
                            key={snap.id}
                            style={{
                              backgroundColor: "var(--bg-surface)",
                              borderRadius: "10px",
                              border: "1px solid var(--border-subtle)",
                              padding: "12px 18px",
                              display: "flex",
                              justifyContent: "space-between",
                              alignItems: "center",
                              fontSize: "12.5px",
                            }}
                          >
                            <div>
                              <div style={{ fontWeight: 700 }}>Ổ {snap.drive_letter} • {new Date(snap.created_at).toLocaleString("vi-VN")}</div>
                              <div style={{ fontSize: "11.5px", color: "var(--text-muted)", marginTop: "2px" }}>
                                Tổng: {formatSize(snap.total_bytes)} | Đã dùng: {formatSize(snap.used_bytes)}
                              </div>
                            </div>
                            <div style={{ fontWeight: 700, color: "#10b981" }}>
                              Trống: {formatSize(snap.free_bytes)}
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                ) : (
                                                        auditHistory.length === 0 ? (
                                                        <div style={{ padding: "50px", textAlign: "center", color: "var(--text-muted)", fontSize: "13px" }}>
                                                          Chưa có lịch sử dọn dẹp nào được ghi nhận.
                                                        </div>
                                                        ) : (
                                                        <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                                          {auditHistory.map((rec) => (
                                                            <div
                                                              key={rec.id}
                                                              style={{
                                                                backgroundColor: "var(--bg-surface)",
                                                                borderRadius: "10px",
                                                                border: "1px solid var(--border-subtle)",
                                                                padding: "14px 20px",
                                                                display: "flex",
                                                                justifyContent: "space-between",
                                                                alignItems: "center",
                                                              }}
                                                            >
                                                              <div>
                                                                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                                                  <span style={{ fontWeight: 700, fontSize: "13px", color: "var(--accent-primary)" }}>{rec.session_id}</span>
                                                                  <span style={{ fontSize: "10px", padding: "2px 6px", borderRadius: "4px", backgroundColor: "var(--bg-app)", color: "var(--text-muted)" }}>
                                                                    {rec.category}
                                                                  </span>
                                                                </div>
                                                                <div style={{ fontSize: "11px", color: "var(--text-muted)", marginTop: "2px" }}>
                                                                  Thời gian: {new Date(rec.timestamp).toLocaleString("vi-VN")} | Đã xóa {rec.items_count} mục
                                                                </div>
                                                              </div>
                                                              </div>
                                                            ))}
                                                          </div>
                                                        )
                                                      )}
                                                    </div>
              ) : activeCleanerPage === "settings" ? (
                /* SETTINGS & LICENSE VIEW */
                <div style={{ display: "flex", flexDirection: "column", gap: "16px", maxWidth: "700px" }}>
                  <div style={{ backgroundColor: "var(--bg-surface)", borderRadius: "10px", border: "1px solid var(--border-subtle)", padding: "20px" }}>
                    <h3 style={{ fontSize: "15px", fontWeight: 700, marginBottom: "12px" }}>Thông Tin Bản Quyền & Thiết Bị</h3>
                    <div style={{ display: "flex", flexDirection: "column", gap: "10px", fontSize: "13px" }}>
                      <div style={{ display: "flex", justifyContent: "space-between" }}>
                        <span style={{ color: "var(--text-muted)" }}>Gói Bản Quyền:</span>
                        <span style={{ fontWeight: 700, color: "#EAB308" }}>👑 {license?.license_type}</span>
                      </div>
                      <div style={{ display: "flex", justifyContent: "space-between" }}>
                        <span style={{ color: "var(--text-muted)" }}>Trạng Thái:</span>
                        <span style={{ fontWeight: 600, color: "var(--success)" }}>{license?.status}</span>
                      </div>
                      <div style={{ display: "flex", justifyContent: "space-between" }}>
                        <span style={{ color: "var(--text-muted)" }}>Thời Gian Còn Lại:</span>
                        <span style={{ fontWeight: 600 }}>
                          {license?.license_type === "PRO_LIFETIME" ? "Vĩnh Viễn (Không giới hạn)" : `${license?.days_remaining ?? 30} ngày`}
                        </span>
                      </div>
                      <div style={{ display: "flex", justifyContent: "space-between" }}>
                        <span style={{ color: "var(--text-muted)" }}>Khách Hàng Cấp Phép:</span>
                        <span style={{ fontWeight: 600 }}>{license?.customer_name || "Chưa kích hoạt"}</span>
                      </div>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                        <span style={{ color: "var(--text-muted)" }}>Mã Phần Cứng (Machine ID):</span>
                        <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                          <span style={{ fontFamily: "monospace", fontWeight: 700 }}>{license?.machine_id}</span>
                          {license?.machine_id && (
                            <button
                              onClick={async () => {
                                await navigator.clipboard.writeText(license.machine_id);
                                setToastMsg(`📋 Đã sao chép Mã máy: ${license.machine_id}`);
                              }}
                              style={{ padding: "2px 8px", fontSize: "11px", borderRadius: "4px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-surface-hover)", color: "var(--text-primary)", cursor: "pointer" }}
                            >
                              📋 Copy
                            </button>
                          )}
                        </div>
                      </div>
                      {license?.campaign_id && (
                        <div style={{ display: "flex", justifyContent: "space-between" }}>
                          <span style={{ color: "var(--text-muted)" }}>Chiến Dịch / Gói:</span>
                          <span style={{ fontWeight: 600 }}>{license.campaign_id} ({license.tier ?? license.license_type})</span>
                        </div>
                      )}
                      {license?.features && license.features.length > 0 && (
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px" }}>
                          <span style={{ color: "var(--text-muted)" }}>Tính Năng Đã Mở:</span>
                          <span style={{ fontSize: "12px", fontWeight: 600, color: "var(--accent-primary)" }}>
                            {license.features.join(", ")}
                          </span>
                        </div>
                      )}
                    </div>

                    <div style={{ marginTop: "16px", paddingTop: "16px", borderTop: "1px solid var(--border-subtle)", display: "flex", gap: "10px" }}>
                      <button
                        onClick={() => setShowLicenseModal(true)}
                        style={{
                          padding: "8px 18px",
                          backgroundColor: "var(--accent-primary)",
                          color: "#fff",
                          border: "none",
                          borderRadius: "6px",
                          fontWeight: 600,
                          fontSize: "12px",
                          cursor: "pointer",
                        }}
                      >
                        Kích Hoạt Chứng Chỉ Mới (.dtl)
                      </button>

                      <button
                        onClick={async () => {
                          setLoading(true);
                          await refreshLicense();
                          setLoading(false);
                          setToastMsg("🔄 Đã đồng bộ kiểm tra lại file license.dtl!");
                        }}
                        style={{
                          padding: "8px 18px",
                          backgroundColor: "var(--bg-surface-hover)",
                          color: "var(--text-primary)",
                          border: "1px solid var(--border-default)",
                          borderRadius: "6px",
                          fontWeight: 600,
                          fontSize: "12px",
                          cursor: "pointer",
                        }}
                      >
                        🔄 Làm Mới Bản Quyền
                      </button>
                    </div>
                  </div>

                  {/* Email OTP Activation & CRM Registration Card */}
                  <div style={{ backgroundColor: "var(--bg-surface)", borderRadius: "10px", border: "1px solid var(--border-subtle)", padding: "20px" }}>
                    <h3 style={{ fontSize: "15px", fontWeight: 700, marginBottom: "8px" }}>Đăng Ký / Đăng Nhập &amp; Kích Hoạt Qua Email</h3>
                    <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginBottom: "12px" }}>
                      Người dùng Miễn phí (nhập mã <code style={{ fontWeight: 700 }}>FREE</code>) hoặc Dùng thử / PRO đều đăng ký qua Email OTP để lưu hồ sơ CRM, nhận hỗ trợ và khôi phục bản quyền khi đổi máy.
                    </p>
                    <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                      <div style={{ display: "flex", gap: "8px" }}>
                        <input
                          type="email"
                          value={authEmail}
                          onChange={(e) => setAuthEmail(e.target.value)}
                          placeholder="Email của bạn (VD: ten@gmail.com)"
                          style={{ flex: 1, padding: "8px 12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-primary)", color: "var(--text-primary)", fontSize: "12px" }}
                        />
                        <button
                          onClick={async () => {
                            const apiBase = (import.meta as unknown as { env?: Record<string, string> }).env?.VITE_ENTITLEMENT_API_URL ?? "http://127.0.0.1:4100";
                            if (!authEmail.includes("@")) {
                              setToastMsg("⚠️ Vui lòng nhập Email hợp lệ.");
                              return;
                            }
                            try {
                              setLoading(true);
                              const res = await fetch(`${apiBase}/v1/auth/request-otp`, {
                                method: "POST",
                                headers: { "Content-Type": "application/json" },
                                body: JSON.stringify({ email: authEmail.trim(), product_id: "omniclean" }),
                              });
                              const data = (await res.json()) as { ok?: boolean; error?: string };
                              if (!res.ok) throw new Error(data.error || "Không gửi được OTP");
                              setOtpRequested(true);
                              setToastMsg("📧 Đã gửi mã OTP tới Email của bạn!");
                            } catch (err) {
                              setToastMsg(`❌ Lỗi gửi OTP: ${err instanceof Error ? err.message : String(err)}`);
                            } finally {
                              setLoading(false);
                            }
                          }}
                          style={{ padding: "8px 14px", backgroundColor: "var(--accent-primary)", color: "#fff", border: "none", borderRadius: "6px", fontWeight: 600, fontSize: "12px", cursor: "pointer" }}
                        >
                          Gửi OTP
                        </button>
                      </div>

                      {otpRequested && (
                        <div style={{ display: "flex", gap: "8px" }}>
                          <input
                            type="text"
                            value={authOtp}
                            onChange={(e) => setAuthOtp(e.target.value)}
                            placeholder="Mã OTP 6 số"
                            style={{ width: "140px", padding: "8px 12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-primary)", color: "var(--text-primary)", fontSize: "12px" }}
                          />
                          <input
                            type="text"
                            value={promoCode}
                            onChange={(e) => setPromoCode(e.target.value)}
                            placeholder="Mã khuyến mãi (tùy chọn, VD: TET2027)"
                            style={{ flex: 1, padding: "8px 12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-primary)", color: "var(--text-primary)", fontSize: "12px" }}
                          />
                          <button
                            onClick={async () => {
                              const apiBase = (import.meta as unknown as { env?: Record<string, string> }).env?.VITE_ENTITLEMENT_API_URL ?? "http://127.0.0.1:4100";
                              try {
                                setLoading(true);
                                const res = await fetch(`${apiBase}/v1/licenses/activate`, {
                                  method: "POST",
                                  headers: { "Content-Type": "application/json" },
                                  body: JSON.stringify({
                                    email: authEmail.trim(),
                                    otp: authOtp.trim(),
                                    machine_id: license?.machine_id ?? "DTPC-0000-0000-0000",
                                    product_id: "omniclean",
                                    promo_code: promoCode.trim() || undefined,
                                  }),
                                });
                                const data = (await res.json()) as { license_content?: string; error?: string };
                                if (!res.ok || !data.license_content) throw new Error(data.error || "Kích hoạt thất bại");
                                const updated: LicenseInfo = await invoke("activate_license", { licenseContent: data.license_content });
                                setLicense(updated);
                                setToastMsg(`🎉 Kích hoạt qua Email thành công! Gói: ${updated.tier ?? updated.license_type}`);
                              } catch (err) {
                                setToastMsg(`❌ ${err instanceof Error ? err.message : String(err)}`);
                              } finally {
                                setLoading(false);
                              }
                            }}
                            style={{ padding: "8px 14px", backgroundColor: "var(--success)", color: "#fff", border: "none", borderRadius: "6px", fontWeight: 600, fontSize: "12px", cursor: "pointer" }}
                          >
                            Xác Nhận Kích Hoạt
                          </button>
                        </div>
                      )}
                    </div>
                  </div>

                  {/* Customer Feedback & Support Card */}
                  <div style={{ backgroundColor: "var(--bg-surface)", borderRadius: "10px", border: "1px solid var(--border-subtle)", padding: "20px" }}>
                    <h3 style={{ fontSize: "15px", fontWeight: 700, marginBottom: "8px" }}>Gửi Phản Hồi & Hỗ Trợ Khách Hàng</h3>
                    <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginBottom: "12px" }}>
                      Gửi góp ý hoặc yêu cầu hỗ trợ trực tiếp; hệ thống sẽ xác nhận và phản hồi qua Email của bạn.
                    </p>
                    <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                      <input
                        type="email"
                        value={feedbackEmail || authEmail}
                        onChange={(e) => setFeedbackEmail(e.target.value)}
                        placeholder="Email liên hệ nhận phản hồi"
                        style={{ padding: "8px 12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-primary)", color: "var(--text-primary)", fontSize: "12px" }}
                      />
                      <textarea
                        rows={3}
                        value={feedbackMsg}
                        onChange={(e) => setFeedbackMsg(e.target.value)}
                        placeholder="Nội dung góp ý hoặc vấn đề bạn đang gặp..."
                        style={{ padding: "8px 12px", borderRadius: "6px", border: "1px solid var(--border-default)", backgroundColor: "var(--bg-primary)", color: "var(--text-primary)", fontSize: "12px", resize: "vertical" }}
                      />
                      <div>
                        <button
                          onClick={async () => {
                            const apiBase = (import.meta as unknown as { env?: Record<string, string> }).env?.VITE_ENTITLEMENT_API_URL ?? "http://127.0.0.1:4100";
                            const targetEmail = (feedbackEmail || authEmail).trim();
                            if (!targetEmail.includes("@") || !feedbackMsg.trim()) {
                              setToastMsg("⚠️ Vui lòng nhập Email và nội dung phản hồi.");
                              return;
                            }
                            try {
                              setLoading(true);
                              const res = await fetch(`${apiBase}/v1/feedback`, {
                                method: "POST",
                                headers: { "Content-Type": "application/json" },
                                body: JSON.stringify({
                                  email: targetEmail,
                                  product_id: "omniclean",
                                  app_version: "1.0.0",
                                  tier: license?.tier ?? license?.license_type ?? "FREE",
                                  message: feedbackMsg.trim(),
                                }),
                              });
                              const data = (await res.json()) as { feedback?: { feedback_id: string }; error?: string };
                              if (!res.ok) throw new Error(data.error || "Không gửi được phản hồi");
                              setFeedbackMsg("");
                              setToastMsg(`✅ Đã gửi phản hồi #${data.feedback?.feedback_id ?? ""}! Vui lòng kiểm tra Email.`);
                            } catch (err) {
                              setToastMsg(`❌ Lỗi gửi phản hồi: ${err instanceof Error ? err.message : String(err)}`);
                            } finally {
                              setLoading(false);
                            }
                          }}
                          style={{ padding: "8px 16px", backgroundColor: "var(--bg-surface-hover)", color: "var(--text-primary)", border: "1px solid var(--border-default)", borderRadius: "6px", fontWeight: 600, fontSize: "12px", cursor: "pointer" }}
                        >
                          ✉️ Gửi Phản Hồi
                        </button>
                      </div>
                    </div>
                  </div>

                  <div style={{ backgroundColor: "var(--bg-surface)", borderRadius: "10px", border: "1px solid var(--border-subtle)", padding: "20px" }}>
                    <h3 style={{ fontSize: "15px", fontWeight: 700, marginBottom: "8px" }}>Bộ Chỉ Mục Đĩa (Index SQLite)</h3>
                    <p style={{ fontSize: "12px", color: "var(--text-secondary)", marginBottom: "12px" }}>
                      Khi bật, tab Cây dung lượng & Treemap dùng index SQLite cục bộ (`storage-core`) để mở tức thì và duyệt Treemap theo từng cấp. Tắt để quay về luồng quét trực tiếp cũ (`scan_disk_tree`).
                    </p>
                    <label style={{ display: "inline-flex", alignItems: "center", gap: "10px", cursor: "pointer", fontSize: "13px", fontWeight: 600 }}>
                      <input
                        type="checkbox"
                        checked={indexEnabled}
                        onChange={(e) => {
                          const next = e.target.checked;
                          setIndexEnabled(next);
                          setTreeData(null);
                          setToastMsg(
                            next
                              ? "✅ Đã bật Index SQLite (`index_enabled = true`)."
                              : "ℹ️ Đã chuyển sang chế độ quét cũ (`index_enabled = false`)."
                          );
                        }}
                      />
                      <span>Sử dụng Index SQLite cục bộ (`index_enabled`)</span>
                    </label>
                  </div>
                </div>
              ) : (
                /* DEFAULT DASHBOARD & SMART CLEAN VIEW */
                <div style={{ display: "flex", flexDirection: "column", gap: "20px" }}>
                  {/* KPI Cards */}
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: "16px" }}>
                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px", borderRadius: "10px", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>Dung Lượng Trống</div>
                      <div style={{ fontSize: "24px", fontWeight: 700, color: "var(--success)", margin: "4px 0" }}>
                        {freeGb} <span style={{ fontSize: "14px" }}>GB</span>
                      </div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Trên tổng {totalGb} GB của Ổ C:</div>
                    </div>

                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px", borderRadius: "10px", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>Mục Tiêu Phát Hiện</div>
                      <div style={{ fontSize: "24px", fontWeight: 700, color: "var(--warning)", margin: "4px 0" }}>
                        {smartCandidates.length} <span style={{ fontSize: "14px" }}>khối rác</span>
                      </div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Quy tắc Smart Clean V2</div>
                    </div>

                    <div style={{ backgroundColor: "var(--bg-surface)", padding: "18px", borderRadius: "10px", border: "1px solid var(--border-subtle)" }}>
                      <div style={{ fontSize: "12px", color: "var(--text-secondary)" }}>Cơ Chế Phục Hồi</div>
                      <div style={{ fontSize: "24px", fontWeight: 700, color: "var(--accent-primary)", margin: "4px 0" }}>
                        100% <span style={{ fontSize: "14px" }}>Recycle Bin</span>
                      </div>
                      <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Zero Fake Restore</div>
                    </div>
                  </div>

                  {/* Danh sách kết quả quét Smart Clean */}
                  <div
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderRadius: "12px",
                      border: "1px solid var(--border-subtle)",
                      overflow: "hidden",
                    }}
                  >
                    <div
                      style={{
                        padding: "14px 20px",
                        borderBottom: "1px solid var(--border-subtle)",
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "center",
                      }}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                        <span style={{ fontWeight: 600, fontSize: "14px" }}>Mục Tiêu Dọn Dẹp Được Đề Xuất</span>
                        {smartCandidates.length > 0 && (
                          <span style={{ fontSize: "12px", color: "var(--text-secondary)" }}>
                            ({selectedIds.size}/{smartCandidates.length} đã chọn)
                          </span>
                        )}
                      </div>
                      {smartCandidates.length > 0 && (
                        <div style={{ display: "flex", gap: "10px" }}>
                          <button
                            onClick={() => {
                              if (selectedIds.size === smartCandidates.length) {
                                setSelectedIds(new Set());
                              } else {
                                setSelectedIds(new Set(smartCandidates.map((c) => c.path)));
                              }
                            }}
                            style={{
                              padding: "6px 12px",
                              fontSize: "12px",
                              backgroundColor: "transparent",
                              color: "var(--text-secondary)",
                              border: "1px solid var(--border-default)",
                              borderRadius: "6px",
                              cursor: "pointer",
                            }}
                          >
                            {selectedIds.size === smartCandidates.length ? "Bỏ chọn tất cả" : "Chọn tất cả"}
                          </button>
                          <button
                            onClick={handleExecuteCleanSelected}
                            disabled={loading || selectedIds.size === 0}
                            style={{
                              padding: "6px 16px",
                              fontSize: "12px",
                              fontWeight: 600,
                              backgroundColor: "var(--danger)",
                              color: "#fff",
                              border: "none",
                              borderRadius: "6px",
                              cursor: "pointer",
                            }}
                          >
                            Dọn {selectedIds.size} Mục Vào Thùng Rác
                          </button>
                        </div>
                      )}
                    </div>

                    <div style={{ display: "flex", flexDirection: "column" }}>
                      {smartCandidates.length === 0 ? (
                        <div style={{ padding: "40px", textAlign: "center", color: "var(--text-muted)", fontSize: "13px" }}>
                          Bấm nút <strong>"Quét Toàn Diện"</strong> ở góc trên bên phải để bắt đầu kiểm tra ổ đĩa với 283 quy tắc Smart Clean.
                        </div>
                      ) : (
                        smartCandidates.map((item) => (
                          <div
                            key={item.id}
                            style={{
                              display: "flex",
                              justifyContent: "space-between",
                              alignItems: "center",
                              padding: "14px 20px",
                              borderBottom: "1px solid var(--border-subtle)",
                            }}
                          >
                            <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
                              <input
                                type="checkbox"
                                checked={selectedIds.has(item.path)}
                                onChange={(e) => {
                                  const updated = new Set(selectedIds);
                                  if (e.target.checked) {
                                    updated.add(item.path);
                                  } else {
                                    updated.delete(item.path);
                                  }
                                  setSelectedIds(updated);
                                }}
                                style={{ width: "16px", height: "16px", cursor: "pointer" }}
                              />
                              <div>
                                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                  <span style={{ fontWeight: 600, fontSize: "13px" }}>{item.name}</span>
                                  <span
                                    style={{
                                      fontSize: "10px",
                                      padding: "2px 6px",
                                      borderRadius: "4px",
                                      backgroundColor: "var(--success-bg)",
                                      color: "var(--success)",
                                    }}
                                  >
                                    Độ an toàn: {item.safety_score}%
                                  </span>
                                  <span
                                    style={{
                                      fontSize: "10px",
                                      padding: "2px 6px",
                                      borderRadius: "4px",
                                      backgroundColor: "rgba(0, 0, 0, 0.2)",
                                      color: "var(--text-muted)",
                                    }}
                                  >
                                    {item.category}
                                  </span>
                                </div>
                                <div style={{ fontSize: "11px", color: "var(--text-secondary)", marginTop: "2px" }}>
                                  {item.description} — <code>{item.path}</code> ({item.items_count} tệp)
                                </div>
                              </div>
                            </div>

                            <div style={{ display: "flex", alignItems: "center", gap: "16px" }}>
                              <span style={{ fontWeight: 700, fontSize: "14px" }}>
                                {(item.size_bytes / 1_048_576).toFixed(1)} MB
                              </span>
                              <button
                                onClick={() => {
                                  invoke("execute_clean_items", { paths: [item.path] }).then(() => {
                                    setToastMsg(`Đã dọn dẹp: ${item.name}`);
                                    setSmartCandidates((prev) => prev.filter((c) => c.id !== item.id));
                                    refreshDrive();
                                  });
                                }}
                                style={{
                                  padding: "6px 14px",
                                  fontSize: "12px",
                                  fontWeight: 600,
                                  backgroundColor: "var(--bg-surface-hover)",
                                  color: "var(--danger)",
                                  border: "1px solid var(--danger)",
                                  borderRadius: "6px",
                                  cursor: "pointer",
                                }}
                              >
                                Dọn vào Thùng Rác
                              </button>
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </div>
              )
            }
          </div>
        </main>
      </div>

          {/* =========================================================================
          MODAL: KÍCH HOẠT BẢN QUYỀN ED25519 OFFLINE
          ========================================================================= */}
                                                {
                                                  showLicenseModal && (
                                                    <div
                                                      style={{
                                                        position: "fixed",
                                                        top: 0,
                                                        left: 0,
                                                        right: 0,
                                                        bottom: 0,
                                                        backgroundColor: "rgba(0, 0, 0, 0.7)",
                                                        display: "flex",
                                                        alignItems: "center",
                                                        justifyContent: "center",
                                                        zIndex: 100,
                                                      }}
                                                    >
                                                      <div
                                                        style={{
                                                          backgroundColor: "var(--bg-surface)",
                                                          borderRadius: "12px",
                                                          border: "1px solid var(--border-default)",
                                                          padding: "24px",
                                                          width: "520px",
                                                          maxWidth: "90vw",
                                                          display: "flex",
                                                          flexDirection: "column",
                                                          gap: "16px",
                                                        }}
                                                      >
                                                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                                          <h3 style={{ fontSize: "16px", fontWeight: 700 }}>👑 Kích Hoạt Bản Quyền MyOffice Pro</h3>
                                                          <button
                                                            onClick={() => setShowLicenseModal(false)}
                                                            style={{ background: "none", border: "none", color: "var(--text-muted)", cursor: "pointer", fontSize: "16px" }}
                                                          >
                                                            ✕
                                                          </button>
                                                        </div>

                                                        <div style={{ fontSize: "12px", color: "var(--text-secondary)", lineHeight: 1.5 }}>
                                                          Mã máy của bạn: <strong style={{ color: "#fff", fontFamily: "monospace" }}>{license?.machine_id}</strong>
                                                          <br />
                                                          Chọn tệp chứng chỉ (<code>.dtl</code>) hoặc dán nội dung vào ô bên dưới:
                                                        </div>

                                                        <div style={{ display: "flex", gap: "10px", alignItems: "center" }}>
                                                          <label
                                                            style={{
                                                              padding: "8px 14px",
                                                              backgroundColor: "var(--accent-primary)",
                                                              color: "#fff",
                                                              borderRadius: "6px",
                                                              fontSize: "12px",
                                                              fontWeight: 600,
                                                              cursor: "pointer",
                                                              display: "inline-flex",
                                                              alignItems: "center",
                                                              gap: "6px",
                                                            }}
                                                          >
                                                            📁 Chọn Tệp license.dtl
                                                            <input
                                                              type="file"
                                                              accept=".dtl,.txt"
                                                              style={{ display: "none" }}
                                                              onChange={(e) => {
                                                                const file = e.target.files?.[0];
                                                                if (file) {
                                                                  const reader = new FileReader();
                                                                  reader.onload = (ev) => {
                                                                    const content = ev.target?.result as string;
                                                                    if (content) {
                                                                      setLicenseInput(content.trim());
                                                                    }
                                                                  };
                                                                  reader.readAsText(file);
                                                                }
                                                              }}
                                                            />
                                                          </label>
                                                          <span style={{ fontSize: "11px", color: "var(--text-muted)" }}>
                                                            Hỗ trợ tải trực tiếp tệp .dtl đã cấp
                                                          </span>
                                                        </div>

                                                        <textarea
                                                          rows={6}
                                                          value={licenseInput}
                                                          onChange={(e) => setLicenseInput(e.target.value)}
                                                          placeholder="-----BEGIN MYOFFICE PRO LICENSE-----&#10;ey...&#10;-----END MYOFFICE PRO LICENSE-----"
                                                          style={{
                                                            backgroundColor: "var(--bg-input)",
                                                            border: "1px solid var(--border-default)",
                                                            borderRadius: "6px",
                                                            padding: "10px",
                                                            color: "#fff",
                                                            fontSize: "12px",
                                                            fontFamily: "monospace",
                                                            resize: "none",
                                                            outline: "none",
                                                          }}
                                                        />

                                                        <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px" }}>
                                                          <button
                                                            onClick={() => setShowLicenseModal(false)}
                                                            style={{
                                                              padding: "8px 16px",
                                                              fontSize: "12px",
                                                              backgroundColor: "transparent",
                                                              color: "var(--text-muted)",
                                                              border: "1px solid var(--border-default)",
                                                              borderRadius: "6px",
                                                              cursor: "pointer",
                                                            }}
                                                          >
                                                            Đóng
                                                          </button>
                                                          <button
                                                            onClick={handleActivateLicense}
                                                            disabled={loading}
                                                            style={{
                                                              padding: "8px 18px",
                                                              fontSize: "12px",
                                                              fontWeight: 600,
                                                              backgroundColor: "#EAB308",
                                                              color: "#000",
                                                              border: "none",
                                                              borderRadius: "6px",
                                                              cursor: "pointer",
                                                            }}
                                                          >
                                                            Xác Thực Chữ Ký Ed25519
                                                          </button>
                                                        </div>
                                                      </div>
                                                    </div>
                                                  )
                                                }

                                                {/* MODAL 2: XÁC NHẬN THU GỌN WSL2 (S07-AC-04, S07-AC-07, S07-AC-10) */ }
                                                {
                                                  wslConfirmPlan && (
                                                    <div
                                                      style={{
                                                        position: "fixed",
                                                        top: 0,
                                                        left: 0,
                                                        right: 0,
                                                        bottom: 0,
                                                        backgroundColor: "rgba(0, 0, 0, 0.75)",
                                                        backdropFilter: "blur(4px)",
                                                        display: "flex",
                                                        alignItems: "center",
                                                        justifyContent: "center",
                                                        zIndex: 10000,
                                                      }}
                                                    >
                                                      <div
                                                        style={{
                                                          backgroundColor: "var(--bg-surface)",
                                                          width: "560px",
                                                          maxWidth: "92vw",
                                                          borderRadius: "12px",
                                                          border: "1px solid var(--border-default)",
                                                          boxShadow: "0 12px 32px rgba(0,0,0,0.5)",
                                                          padding: "24px",
                                                          display: "flex",
                                                          flexDirection: "column",
                                                          gap: "16px",
                                                        }}
                                                      >
                                                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                                          <h3 style={{ fontSize: "16px", fontWeight: 700, display: "flex", alignItems: "center", gap: "8px" }}>
                                                            <span>🐧</span> Kế Hoạch Thu Gọn Đĩa Ảo: {wslConfirmPlan.distro_name}
                                                          </h3>
                                                          {!wslCompacting && (
                                                            <button
                                                              onClick={() => {
                                                                setWslConfirmPlan(null);
                                                                setWslRiskAcknowledged(false);
                                                              }}
                                                              style={{ background: "none", border: "none", color: "var(--text-muted)", cursor: "pointer", fontSize: "16px" }}
                                                            >
                                                              ✕
                                                            </button>
                                                          )}
                                                        </div>

                                                        <div style={{ display: "flex", gap: "16px", backgroundColor: "var(--bg-app)", padding: "12px 16px", borderRadius: "8px" }}>
                                                          <div>
                                                            <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Dung lượng hiện tại</div>
                                                            <div style={{ fontSize: "15px", fontWeight: 700 }}>
                                                              {(wslConfirmPlan.vhdx_bytes / 1073741824).toFixed(2)} GB
                                                            </div>
                                                          </div>
                                                          <div>
                                                            <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Ước tính giải phóng</div>
                                                            <div style={{ fontSize: "15px", fontWeight: 700, color: "#10b981" }}>
                                                              {wslConfirmPlan.estimate_reclaim
                                                                ? `~${(wslConfirmPlan.estimate_reclaim / 1073741824).toFixed(2)} GB`
                                                                : "Tùy thuộc fstrim"}
                                                            </div>
                                                          </div>
                                                          <div>
                                                            <div style={{ fontSize: "11px", color: "var(--text-muted)" }}>Kế hoạch ID</div>
                                                            <div style={{ fontSize: "12px", fontFamily: "monospace", color: "var(--text-secondary)" }}>
                                                              {wslConfirmPlan.plan_id.slice(0, 16)}...
                                                            </div>
                                                          </div>
                                                        </div>

                                                        {/* 4 CẢNH BÁO ĐỎ BẮT BUỘC (S07-AC-04) */}
                                                        <div
                                                          style={{
                                                            backgroundColor: "rgba(239, 68, 68, 0.08)",
                                                            border: "1px solid #ef4444",
                                                            borderRadius: "8px",
                                                            padding: "14px 16px",
                                                            display: "flex",
                                                            flexDirection: "column",
                                                            gap: "8px",
                                                          }}
                                                        >
                                                          <div style={{ fontWeight: 700, color: "#ef4444", fontSize: "13px", display: "flex", alignItems: "center", gap: "6px" }}>
                                                            <span>🚨</span> CẢNH BÁO AN TOÀN QUAN TRỌNG TRƯỚC KHI THU GỌN:
                                                          </div>
                                                          <ul style={{ margin: 0, paddingLeft: "18px", fontSize: "12px", color: "var(--text-primary)", lineHeight: 1.5 }}>
                                                            <li>Bản phân phối WSL và các tiến trình liên quan sẽ bị tắt hoàn toàn trong quá trình thu gọn.</li>
                                                            <li>Quá trình này không thể hoàn tác và không thể hủy ngang khi diskpart đang chạy.</li>
                                                            <li>Vui lòng lưu lại toàn bộ công việc đang mở trong WSL và đóng các ứng dụng sử dụng WSL.</li>
                                                            <li>Không tắt nguồn máy tính hoặc rút ổ cứng trong suốt quá trình.</li>
                                                          </ul>
                                                        </div>

                                                        {/* Checkbox xác nhận rủi ro */}
                                                        <label style={{ display: "flex", alignItems: "center", gap: "10px", fontSize: "13px", cursor: "pointer" }}>
                                                          <input
                                                            type="checkbox"
                                                            checked={wslRiskAcknowledged}
                                                            onChange={(e) => setWslRiskAcknowledged(e.target.checked)}
                                                            disabled={wslCompacting}
                                                          />
                                                          <span style={{ fontWeight: 600 }}>
                                                            Tôi đã đọc kỹ 4 cảnh báo trên và xác nhận tiến hành thu gọn
                                                          </span>
                                                        </label>

            {/* Trạng thái tiến trình thu gọn thời gian thực (S07 Live Progress) */}
            {wslCompacting && (
              <div
                style={{
                  backgroundColor: "rgba(99, 102, 241, 0.08)",
                  border: "1px solid var(--accent-primary)",
                  borderRadius: "8px",
                  padding: "12px 14px",
                  display: "flex",
                  flexDirection: "column",
                  gap: "6px",
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                  <span style={{ fontSize: "12px", fontWeight: 700, color: "var(--accent-primary)", display: "flex", alignItems: "center", gap: "6px" }}>
                    <span>⏳</span>
                    <span>Tiến trình: {wslProgress?.phase ? `Giai đoạn ${wslProgress.phase.toUpperCase()}` : "Đang thực thi Diskpart..."}</span>
                  </span>
                  <span style={{ fontSize: "11px", color: "#f59e0b", fontWeight: 600 }}>
                    ⚠️ Không thể hủy ngang (S07-AC-10)
                  </span>
                </div>
                <div style={{ fontSize: "12px", color: "var(--text-primary)" }}>
                  {wslProgress?.message || "Đang chạy diskpart compact vdisk để thu gọn tệp đĩa ảo..."}
                </div>
                <div style={{ fontSize: "11px", color: "#f59e0b", lineHeight: 1.4, marginTop: "2px" }}>
                  💡 <em>Lưu ý: Với dung lượng đĩa ảo <strong>{(wslConfirmPlan.vhdx_bytes / 1073741824).toFixed(2)} GB</strong>, Windows Diskpart cần từ <strong>5 – 15 phút</strong> để đọc, dịch chuyển và nén toàn bộ khối dữ liệu. Vui lòng giữ nguồn máy tính ổn định, không tắt ứng dụng!</em>
                </div>
              </div>
            )}

            {/* Nút hành động */}
            <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px", marginTop: "4px" }}>
              <button
                onClick={() => {
                  setWslConfirmPlan(null);
                  setWslRiskAcknowledged(false);
                }}
                disabled={wslCompacting}
                style={{
                  padding: "8px 16px",
                  fontSize: "12px",
                  backgroundColor: "transparent",
                  color: "var(--text-muted)",
                  border: "1px solid var(--border-default)",
                  borderRadius: "6px",
                  cursor: wslCompacting ? "not-allowed" : "pointer",
                }}
              >
                Hủy bỏ
              </button>

              <button
                onClick={handleWslExecuteCompact}
                disabled={!wslRiskAcknowledged || wslCompacting}
                style={{
                  padding: "8px 20px",
                  fontSize: "12px",
                  fontWeight: 600,
                  backgroundColor: !wslRiskAcknowledged || wslCompacting ? "var(--border-default)" : "var(--accent-primary)",
                  color: "#fff",
                  border: "none",
                  borderRadius: "6px",
                  cursor: !wslRiskAcknowledged || wslCompacting ? "not-allowed" : "pointer",
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                }}
              >
                <span>{wslCompacting ? "⏳" : "🛡️"}</span>
                <span>{wslCompacting ? "Đang thu gọn (Không thể hủy)..." : "Bắt Đầu Thu Gọn (Yêu cầu UAC Admin)"}</span>
              </button>
            </div>
          </div>
        </div>
      )}

      {/* MODAL 3: XÁC NHẬN CHUYỂN SPARSE VỀ THƯỜNG (S07-AC-02) */}
      {wslConvertConfirmDistro && (
        <div
          style={{
            position: "fixed",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: "rgba(0, 0, 0, 0.75)",
            backdropFilter: "blur(4px)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 10000,
          }}
        >
          <div
            style={{
              backgroundColor: "var(--bg-surface)",
              width: "480px",
              maxWidth: "90vw",
              borderRadius: "12px",
              border: "1px solid var(--border-default)",
              boxShadow: "0 12px 32px rgba(0,0,0,0.5)",
              padding: "24px",
              display: "flex",
              flexDirection: "column",
              gap: "16px",
            }}
          >
            <h3 style={{ fontSize: "16px", fontWeight: 700 }}>
              ⚠️ Chuyển Đổi Về Đĩa Thường (set-sparse false)
            </h3>

            <div style={{ fontSize: "13px", color: "var(--text-secondary)", lineHeight: 1.5 }}>
              Bạn có chắc chắn muốn chuyển bản phân phối <strong>{wslConvertConfirmDistro.name}</strong> từ đĩa Sparse về đĩa thường?
              <br /><br />
              Lệnh sau sẽ được thực thi:
              <br />
              <code style={{ display: "block", marginTop: "6px", padding: "8px 12px", backgroundColor: "var(--bg-app)", borderRadius: "4px", color: "#38bdf8", fontFamily: "monospace", fontSize: "12px" }}>
                wsl.exe --manage {wslConvertConfirmDistro.name} --set-sparse false
              </code>
            </div>

            <div style={{ display: "flex", justifyContent: "flex-end", gap: "10px" }}>
              <button
                onClick={() => setWslConvertConfirmDistro(null)}
                disabled={wslConverting}
                style={{
                  padding: "8px 16px",
                  fontSize: "12px",
                  backgroundColor: "transparent",
                  color: "var(--text-muted)",
                  border: "1px solid var(--border-default)",
                  borderRadius: "6px",
                  cursor: wslConverting ? "not-allowed" : "pointer",
                }}
              >
                Hủy
              </button>
              <button
                onClick={handleWslConvertNonsparse}
                disabled={wslConverting}
                style={{
                  padding: "8px 18px",
                  fontSize: "12px",
                  fontWeight: 600,
                  backgroundColor: "#f59e0b",
                  color: "#000",
                  border: "none",
                  borderRadius: "6px",
                  cursor: wslConverting ? "not-allowed" : "pointer",
                }}
              >
                {wslConverting ? "⏳ Đang chuyển..." : "Xác Nhận Chuyển Đổi"}
              </button>
            </div>
          </div>
        </div>
      )}
      {pathContextMenu && (
        <div
          onClick={(e) => e.stopPropagation()}
          style={{
            position: "fixed",
            top: pathContextMenu.y,
            left: pathContextMenu.x,
            zIndex: 10000,
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border-default)",
            borderRadius: "8px",
            boxShadow: "0 10px 30px rgba(0, 0, 0, 0.45)",
            padding: "6px",
            minWidth: "230px",
            display: "flex",
            flexDirection: "column",
            gap: "4px",
          }}
        >
          <button
            onClick={() => void copyPathToClipboard(pathContextMenu.path)}
            style={{
              textAlign: "left",
              padding: "8px 12px",
              fontSize: "12.5px",
              fontWeight: 600,
              backgroundColor: "transparent",
              color: "var(--text-primary)",
              border: "none",
              borderRadius: "6px",
              cursor: "pointer",
            }}
          >
            📋 Sao chép đường dẫn {pathContextMenu.kind === "folder" ? "thư mục" : "tệp"}
          </button>
          {pathContextMenu.kind === "file" && (
            <button
              onClick={() => {
                const idx = Math.max(
                  pathContextMenu.path.lastIndexOf("\\"),
                  pathContextMenu.path.lastIndexOf("/")
                );
                const parentDir = idx > 0 ? pathContextMenu.path.slice(0, idx) : pathContextMenu.path;
                void copyPathToClipboard(parentDir);
              }}
              style={{
                textAlign: "left",
                padding: "8px 12px",
                fontSize: "12.5px",
                fontWeight: 500,
                backgroundColor: "transparent",
                color: "var(--text-secondary)",
                border: "none",
                borderRadius: "6px",
                cursor: "pointer",
              }}
            >
              📁 Sao chép thư mục chứa tệp
            </button>
          )}
        </div>
      )}
    </div>
  );
}

