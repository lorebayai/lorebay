import { useEffect, useState } from "react";

const revise = "story:revise";

export function reviseInStory() {
  window.dispatchEvent(new Event(revise));
}

/** Turns true once a story's play revises what it shows. */
export function useStoryRevision() {
  const [revised, setRevised] = useState(false);
  useEffect(() => {
    const on = () => {
      setRevised(true);
    };
    window.addEventListener(revise, on);
    return () => {
      window.removeEventListener(revise, on);
    };
  }, []);
  return revised;
}
