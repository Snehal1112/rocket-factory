import { type SyntheticEvent, useState } from "react";

// The open state of a <details> that starts as `auto` and then keeps the user's own choice, even
// when `auto` changes later. A toggle that only follows the rendered value is not a user choice.
export function useFold(auto: boolean) {
  const [choice, setChoice] = useState<boolean | null>(null);
  const open = choice ?? auto;
  const onToggle = (event: SyntheticEvent<HTMLDetailsElement>) => {
    if (event.currentTarget.open !== open) setChoice(event.currentTarget.open);
  };
  return { open, onToggle };
}
