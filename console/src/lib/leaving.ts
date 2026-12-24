let leaving = false;

/**
 * Whether the page is going somewhere it comes back from with every form as it was, such as the
 * sign-in: then there is nothing to warn of.
 */
export const isLeaving = (): boolean => leaving;

export const leaveFor = (address: string): void => {
  leaving = true;
  window.location.assign(address);
};

export const loadAgain = (): void => {
  leaving = true;
  window.location.reload();
};
