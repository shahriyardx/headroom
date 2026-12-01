export type Risk = 'safe' | 'review' | 'careful';

export interface Reason {
  ok: boolean;
  text: string;
}

export interface Item {
  id: string;
  area: string;
  group: string;
  name: string;
  path: string | null;
  size: number;
  risk: Risk;
  selected: boolean;
  reasons: Reason[];
  meta: string | null;
  children: Item[];
  /** Apps only. */
  icon?: string | null;
  kind?: string | null;
  locked?: boolean;
  /** Set by leaves() for project folders: the project's id. */
  parent?: string;
}

export interface ScanResult {
  home: string;
  os: string;
  items: Item[];
  disk: { total: number; used: number; free: number };
  errors: { area: string; message: string }[];
}

export interface CleanResult {
  freed: number;
  failed: { id: string; name: string; message: string }[];
  /** Ids whose action finished without an error. */
  done: string[];
}

export type Progress =
  | { kind: 'area'; area: string; size: number; count: number; safe: number; review: number; careful: number; items: Item[] }
  | { kind: 'tick'; files: number; path: string };

/** 'done': finished, but no space freed (moved to the Trash, handed to Steam). */
export type Step = 'start' | 'ok' | 'done' | 'fail';

export interface Job {
  ids: string[];
  names: Record<string, string>;
  sizes: Record<string, number>;
  total: number;
  steps: Record<string, Step>;
  current: string;
  freed: number;
  done: boolean;
  secs: number;
  started: number;
}
