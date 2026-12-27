/** What is loaded before any of this area is opened, so it is short. */
export const words = {
  settings: "Settings",
  setting: "Setting",
  signIn: "Change how people sign in",
  signInWords: "sign in passkey password second step rules security",
  lasting: "Change how long a sign-in lasts",
  lastingWords: "session timeout idle logout",
  agents: "Change whether agents wait for a person",
  agentsWords: "agent approval approve risky yes",
  mail: "Set up mail",
  mailWords: "smtp email letters invitations",
  log: "Change how long the log is kept",
  logWords: "audit retention",
  name: "Rename the organization",
  nameWords: "name title",
  told: {
    organization_changed: "changed the organization: {changes}",
    sign_in_rules_changed: "changed the sign-in rules: {changes}",
    mail_settings_changed: "changed how invitations are sent",
    mail_settings_removed: "removed the organization's mail server",
  },
  changed: {
    methods: "the ways to sign in",
    second_step: "whether a second step is asked",
    idle_minutes: "how long someone may be away",
    longest_hours: "how long a sign-in counts",
    audit_kept_days: "how long the log is kept",
    agents_need_approval: "whether risky changes by agents wait for a person",
  },
  fixes: {
    version_old: "Somebody else changed this meanwhile. Look at what it is now, and save again.",
  },
} as const;
