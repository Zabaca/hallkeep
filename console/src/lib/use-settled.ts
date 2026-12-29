import { useEffect, useState } from "react";

/** What is typed, a moment after it stops changing. */
export const useSettled = (value: string, after: number) => {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), after);
    return () => clearTimeout(timer);
  }, [value, after]);
  return settled;
};
