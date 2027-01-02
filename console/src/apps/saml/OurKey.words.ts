export const words = {
  none: (app: string) =>
    `Your organization has no certificate yet, and ${app} checks each sign-in with one. Make it first: until then an address below may answer nothing.`,
  make: "Make the certificate",
  making: "Making…",
  made: "The certificate is made. What stands below is ready to copy.",
  two: "Your organization has two certificates at the moment. This is the one that a new app gets.",
} as const;
