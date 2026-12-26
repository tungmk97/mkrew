"use client";

import { useSearchParams } from "next/navigation";

export function ContinueButton() {
  const next = useSearchParams().get("next") ?? "/home";

  function proceed() {
    if (next.startsWith("/")) {
      window.location.assign(next);
    } else {
      window.location.assign("/home");
    }
  }

  return (
    <button type="button" onClick={proceed}>
      Continue
    </button>
  );
}
