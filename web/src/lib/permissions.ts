import type { Profile } from "./types";

export function can(profile: Pick<Profile, "role" | "permissions">, permission: string): boolean {
  return profile.role === "superadmin" || profile.permissions.includes(permission);
}
