import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  ChildrenPage,
  JunkScan,
  JunkTrashReport,
  ScanEvent,
  SortKey,
  Source,
  TrashReport,
} from "./types";

/**
 * Start a scan. Progress, completion and failure arrive through `onEvent`;
 * the promise resolves with the new scan id as soon as the scan has started.
 */
export function startScan(
  root: string,
  options: { oneFilesystem: boolean },
  onEvent: (event: ScanEvent) => void,
): Promise<string> {
  const channel = new Channel<ScanEvent>();
  channel.onmessage = onEvent;
  return invoke<string>("start_scan", { root, options, onProgress: channel });
}

export function cancelScan(scanId: string): Promise<boolean> {
  return invoke<boolean>("cancel_scan", { scanId });
}

export function getChildren(
  scanId: string,
  nodeId: number,
  offset: number,
  limit: number,
  sort: SortKey,
): Promise<ChildrenPage> {
  return invoke<ChildrenPage>("get_children", {
    scanId,
    nodeId,
    offset,
    limit,
    sort,
  });
}

export function trashNodes(scanId: string, ids: number[]): Promise<TrashReport> {
  return invoke<TrashReport>("trash_nodes", { scanId, ids });
}

export function revealNode(scanId: string, nodeId: number): Promise<void> {
  return invoke<void>("reveal_node", { scanId, nodeId });
}

export function getSources(): Promise<Source[]> {
  return invoke<Source[]>("get_sources");
}

export function scanJunkRoot(): Promise<JunkScan> {
  return invoke<JunkScan>("scan_junk_root");
}

export function trashJunkItems(scanId: string, ids: number[]): Promise<JunkTrashReport> {
  return invoke<JunkTrashReport>("trash_junk_items", { scanId, ids });
}

export function revealJunkItem(scanId: string, id: number): Promise<void> {
  return invoke<void>("reveal_junk_item", { scanId, id });
}
