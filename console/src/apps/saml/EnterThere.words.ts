export const words = {
  none: (app: string) =>
    `${app} checks each sign-in with a certificate, and your organization has none yet. Make it first: until then an address below may answer nothing.`,
  make: "Make the certificate",
  making: "Making…",
  made: "The certificate is made. What stands below is ready to copy.",
  two: "Your organization has two certificates at the moment. This is the one that a new app gets.",
} as const;
