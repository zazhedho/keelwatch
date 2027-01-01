export type Envelope<T> = {
  data?: T;
  total_data?: number;
  total_pages?: number;
  current_page?: number;
  next_page?: boolean;
  prev_page?: boolean;
  limit?: number;
};

export type Machine = {
  id: string;
  name: string;
  note: string;
  monitors: { up: number; down: number; pending: number; paused: number };
  created_at: string;
  updated_at: string;
};

export type HistoryHour = "up" | "down" | "unknown" | "none";

export type Monitor = {
  id: string;
  machine_id: string;
  name: string;
  url: string;
  expected_status: number | null;
  paused: boolean;
  state: "pending" | "up" | "down";
  down_since: string | null;
  last_checked_at: string | null;
  observed_at?: string;
  last_latency_ms: number | null;
  uptime_24h: number | null;
  // A server older than the app leaves out the next three.
  history?: HistoryHour[];
  down_error_kind?: string | null;
  down_status_code?: number | null;
  created_at: string;
  updated_at: string;
};

export type MonitorDetail = Monitor & {
  uptime: { day: number | null; week: number | null; month: number | null };
};

export type Latency = {
  observed_at: string;
  points: { started_at: string; latency_ms: number | null; down: boolean }[];
};

export type Settings = { language: string };

export type Check = {
  checked_at: string;
  outcome: "up" | "down" | "unknown";
  status_code: number | null;
  latency_ms: number | null;
  error_kind: string | null;
};

export type Incident = {
  id: string;
  started_at: string;
  ended_at: string | null;
  error_kind: string;
  status_code: number | null;
};

export type Profile = {
  id: string;
  name: string;
  email: string;
  role: string;
  permissions: string[];
};

export type User = {
  id: string;
  name: string;
  email: string;
  role: { id: string; name: string; display_name: string };
  created_at: string;
  updated_at: string;
};

export type Session = {
  id: string;
  ip: string;
  user_agent: string;
  login_at: string;
  last_activity: string;
  current: boolean;
};
