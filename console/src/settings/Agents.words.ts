export const words = {
  form: "Risky changes by agents",
  wait: "Risky changes by agents wait for a person",
  on: "A risky change that an agent asks for waits until a person says yes, for a day at most. Risky is what can let somebody in, lock people out or lose what is kept. Making somebody an admin and changing how people sign in are two of them, and so is changing who somebody is at an app that uses SAML.",
  off: "An agent makes a risky change at once, and nobody is asked first.",
  next: "What happens then",
  turnedOff:
    "An agent does at once all that its role and its key allow. One with the role admin can make people admins and change how everyone signs in, and nobody is asked first. The audit log still says what each agent did.",
  turnedOn:
    "A risky change then waits until a person says yes. What agents did before stays as it is.",
  people: "Only a person changes this, never an agent.",
} as const;
