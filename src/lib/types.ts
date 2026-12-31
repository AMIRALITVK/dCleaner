export type NodeKind = "dir" | "file" | "symlink" | "other";

export type SortKey = "sizeDesc" | "sizeAsc" | "apparentDesc" | "nameAsc" | "nameDesc";

export interface ChildRow {
  id: number;
  name: string;
  /** Recursive disk usage in bytes (allocated blocks * 512). */
  size: number;
  /** Recursive apparent size in bytes. */
  apparent: number;
  kind: NodeKind;
  unreadable: boolean;
  cloudOnly: boolean;
  hardlinkDup: boolean;
  hasChildren: boolean;
  dirs: number;
  files: number;
}

export interface FolderInfo {
  id: number;
  name: string;
  /** "dir" for folders; a single-file scan root reports its own kind here. */
  kind: NodeKind;
  size: number;
  apparent: number;
  dirs: number;
  files: number;
  unreadable: boolean;
  cloudOnly: boolean;
}

export interface ChildrenPage {
  total: number;
  offset: number;
  items: ChildRow[];
  folder: FolderInfo;
}

export interface ScanSummary {
  scanId: string;
  rootPath: string;
  rootName: string;
  totalSize: number;
  totalApparent: number;
  dirs: number;
  files: number;
  unreadableDirs: number;
  cloudOnly: number;
  hardlinkDups: number;
  elapsedMs: number;
  cancelled: boolean;
  oneFilesystem: boolean;
}

export interface ScanProgress {
  dirs: number;
  files: number;
  bytes: number;
  unreadableDirs: number;
  cloudOnly: number;
  elapsedMs: number;
}

export type ScanEvent =
  | ({ type: "progress"; scanId: string } & ScanProgress)
  | { type: "finished"; summary: ScanSummary }
  | { type: "failed"; scanId: string; message: string };

export interface TrashItemResult {
  id: number;
  name: string;
  ok: boolean;
  error: string | null;
}

export interface TrashReport {
  results: TrashItemResult[];
  trashed: number;
  failed: number;
  summary: ScanSummary;
}

export interface Crumb {
  id: number;
  name: string;
}

export type SourceIcon = "volume" | "home" | "apps" | "desktop" | "documents" | "downloads";

export interface Source {
  id: string;
  label: string;
  path: string;
  hint: string;
  icon: SourceIcon;
}

export interface TrashDialogItem {
  id: number;
  name: string;
  size: number;
  kind: NodeKind;
}

export interface JunkCandidate {
  id: number;
  name: string;
  kind: string;
  size: number;
  apparent: number;
  appName: string;
  bundleId: string | null;
  orphan: boolean;
  path: string;
  isDir: boolean;
}

export interface JunkScan {
  scanId: string;
  candidates: JunkCandidate[];
  unreadableDirs: number;
}

export interface JunkTrashReport {
  results: TrashItemResult[];
  trashed: number;
  failed: number;
  scanId: string;
  candidates: JunkCandidate[];
  unreadableDirs: number;
}
