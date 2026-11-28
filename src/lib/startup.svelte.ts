export interface StartupEntry {
  id: string;
  name: string;
  detail: string;
  kind: string;
  on: boolean;
  /** Changing it shows the admin prompt (Windows machine-wide entries). */
  admin: boolean;
}

/** Startup apps, loaded when the Startup page first opens. */
export const startup = $state({ items: null as StartupEntry[] | null });
