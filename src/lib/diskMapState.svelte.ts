import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface MapNode {
  name: string;
  path: string;
  size: number;
  files: number;
  dir: boolean;
  days: number;
}

/** Disk map state. Kept outside the page so leaving and coming back is instant. */
export const map = $state({
  root: null as MapNode | null,
  /** The folder shown now. */
  current: null as MapNode | null,
  nodes: [] as MapNode[],
  selected: null as string | null,
  building: false,
  files: 0,
  /** Folders above `current`, for the up button. */
  trail: [] as MapNode[],

  async build() {
    this.building = true;
    this.files = 0;
    const stop = await listen<number>('map-progress', (e) => (this.files = e.payload));
    try {
      this.root = await invoke<MapNode>('map_build');
      this.trail = [];
      await this.show(this.root);
    } finally {
      stop();
      this.building = false;
    }
  },

  async show(node: MapNode) {
    this.nodes = await invoke<MapNode[]>('map_list', { path: node.path });
    this.current = node;
    this.selected = null;
  },

  async open(path: string) {
    const node = this.nodes.find((n) => n.path === path);
    if (!node?.dir || !this.current) return;
    this.trail.push(this.current);
    await this.show(node);
  },

  async up() {
    const parent = this.trail.pop();
    if (parent) await this.show(parent);
  },

  /** After `size` bytes were moved to the Trash from the folder shown now. */
  async afterTrash(size: number) {
    const done = new Set<string>();
    for (const n of [this.root, ...this.trail, this.current]) {
      if (n && !done.has(n.path)) {
        done.add(n.path);
        n.size = Math.max(0, n.size - size);
      }
    }
    if (this.current) this.nodes = await invoke<MapNode[]>('map_list', { path: this.current.path });
    this.selected = null;
  },
});

