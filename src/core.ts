import { invoke } from "@tauri-apps/api/core";
import type {LocaleState,LanguagePreference} from './localization.ts';
export interface Manifest {
  id: string;
  name: string;
  icon?: string;
  icons?: Record<string,string>;
  version: string;
  apiVersion: string;
  target: string;
  entry: string;
  settings?: unknown;
  localizations?: import('../packages/localization/index.js').Catalogs;
  updateSource?: { repository: string; tagPrefix: string };
}
export interface OfficialPlugin {localizations?:import('../packages/localization/index.js').Catalogs; id: string; name: string; description: string; tagPrefix: string; icon: string; icons?:Record<string,string>; iconData?:string; order: number }
export interface OfficialCatalog { plugins: OfficialPlugin[]; fetchedAt: number; error: string | null }
export interface Plugin {
  directory: string;
  manifest: Manifest;
  status: "unloaded" | "starting" | "running" | "stopping" | "failed";
  instanceId: string | null;
  pid: number | null;
  startedAt: number | null;
  error: string | null;
  cleanupComplete: boolean;
  enabled: boolean;
  pendingRestart: boolean;
  pendingVersion: string | null;
  updateError: string | null;
}
export interface UpdateMirror { name: string; prefix: string; enabled: boolean }
export interface UpdateNetwork { revision: number; fallbackEnabled: boolean; disabledBuiltins: string[]; customMirrors: UpdateMirror[] }
export interface BuiltinMirror { id: string; prefix: string; supportsApi: boolean }
export interface MirrorDiagnostic { name: string; ok: boolean; elapsedMs: number; error: string | null }
export interface WeatherVisual { kind:"clear"|"cloudy"|"overcast"|"fog"|"rain"|"snow"|"storm"; intensity:number; isDay:boolean; wind:number; mixed:boolean }
export interface WeatherSnapshot { revision:number;enabled:boolean;status:"disabled"|"fetching"|"ready"|"stale"|"unavailable";visual:WeatherVisual|null;expiresAt:number|null;cacheProblem:"cleanup"|"write"|null }
export interface Snapshot {
  weather?: WeatherSnapshot;
  locale?: LocaleState;
  network?: NetworkSnapshot;
  connectedServers: number;
  connectingServers: number;
  version: string;
  target: string;
  os: string;
  arch: string;
  startedAt: number;
  uptimeMs: number;
  dataDirectory: string;
  logDirectory: string;
  preferences: { theme: string; weatherAmbienceEnabled?:boolean; language?:LanguagePreference; automaticUpdates: boolean; updateNetwork?: UpdateNetwork; closeBehavior?:'background'|'exit'; backgroundCloseExplained?:boolean };
  updateMirrors?: BuiltinMirror[];
  plugins: Plugin[];
  unreadCount: number;
  storageErrors: string[];
  restartRequired: boolean;
  startedWithoutPlugins: boolean;
}
export interface NetworkTotal { serverId: string; name?: string; pluginId?: string; sent: string; received: string; sentPerSecond: number; receivedPerSecond: number; ratePending?: boolean; quality: string }
export interface NetworkSnapshot { servers: NetworkTotal[]; plugins: NetworkTotal[]; note: string; connections?: import("./connections").ConnectionView[] }
export interface Update {
  id: string;
  phase: string;
  version: string | null;
  notes: string;
  downloadedBytes: number;
  totalBytes: number | null;
  error: string | null;
  errorStage?: string | null;
  readyVersion?: string | null;
  readyApi?: string | null;
  requiredApi?: string | null;
  retryAt?: number | null;
  checkedAt?: number | null;
  network?: { endpoint: string; attempt: number; error: string | null } | null;
}
export interface UpdateOverview { paused?: boolean; pausing?: boolean; explanationSeen?: boolean; checkFailures?: number; incompatiblePlugins?: string[]; checking: boolean; busy: boolean; lastCheckedAt: number; nextCheckAt: number; error?: string | null }
export interface OfficialPreparation { phase: string; catalog: OfficialCatalog | null; error: string | null }
export interface UpdateSnapshot { items: Record<string, Update>; overview: UpdateOverview; officialPreparation: OfficialPreparation | null }
export interface Log {
  id: string;
  receivedAt: number;
  source: string;
  pluginId: string | null;
  instanceId: string | null;
  level: string;
  message: string;
  fields: unknown;
}
export interface Message {
  action?: "openUpdates";
  id: string;
  receivedAt: number;
  source: string;
  pluginId: string | null;
  instanceId: string | null;
  level: string;
  title: string;
  body: string;
  read: boolean;
  count: number;
}
export interface Filter {
  pluginId: string;
  level: string;
  query: string;
  since?: number;
  until?: number;
}
export const core = {
  network: () => invoke<NetworkSnapshot>("network_snapshot"),
  sample: () => invoke<Pick<NetworkSnapshot,"servers"|"plugins">>("network_sample"),
  unread: () => invoke<number>("unread_count"),
  snapshot: () => invoke<Snapshot>("snapshot"),
  add: (directory: string) => invoke<string>("add_plugin", { directory }),
  officialPlugins: (refresh = false) => invoke<OfficialCatalog>("official_plugins", { refresh }),
  installOfficial: (id: string) => invoke<string>("install_official_plugin", { id }),
  retryOfficialPreparation: () => invoke<void>("retry_official_preparation"),
  enabled: (id: string, enabled: boolean) => invoke<void>("set_plugin_enabled", { id, enabled }),
  updateSource: (id: string, source: Manifest["updateSource"] | null, expected?: { source: Manifest["updateSource"] | null }) => invoke<void>("set_plugin_update_source", { id, source, expected }),
  updates: () => invoke<UpdateSnapshot>("update_snapshot"),
  checkUpdates: () => invoke<void>("check_updates"),
  pauseDownloads: (paused: boolean) => invoke<void>("pause_update_downloads", { paused }),
  retryUpdates: (id?: string) => invoke<void>("retry_updates", { id: id ?? null }),
  acknowledgeUpdates: () => invoke<void>("acknowledge_update_explanation"),
  automaticUpdates: (enabled: boolean) => invoke<void>("set_automatic_updates", { enabled }),
  updateNetwork: (preferences: UpdateNetwork) => invoke<UpdateNetwork>("set_update_network", { expectedRevision: preferences.revision, preferences }),
  testMirror: (prefix: string | null) => invoke<MirrorDiagnostic[]>("test_update_mirror", { prefix }),
  checkUpdate: (id: string) => invoke<void>("check_update", { id }),
  forget: (id: string) => invoke<void>("forget_plugin", { id }),
  theme: (theme: string) => invoke<void>("set_theme", { theme }),
  weatherAmbienceEnabled: (enabled:boolean) => invoke<void>('set_weather_ambience_enabled',{enabled}),
  language: (language:LanguagePreference) => invoke<LocaleState>('set_language',{language}),
  closeBehavior: (behavior:'background'|'exit') => invoke<void>('set_close_behavior',{behavior}),
  logs: (filter: Filter, reuseHistory = false) => invoke<Log[]>("read_logs", { filter, reuseHistory }),
  messages: () => invoke<Message[]>("read_messages"),
  markRead: (id: string | null) => invoke<void>("mark_read", { id }),
  ready: () => invoke<void>("frontend_ready"),
};
