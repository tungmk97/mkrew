"use client";

import { useRouter, useSearchParams } from "next/navigation";

const STEPS: Record<string, string> = {
  billing: "/onboarding/billing",
  team: "/onboarding/team",
};

export function ContinueButton() {
  const router = useRouter();
  const step = useSearchParams().get("step") ?? "";

  return (
    <button
      type="button"
      onClick={() => router.push(Object.hasOwn(STEPS, step) ? STEPS[step] : "/home")}
    >
      Continue
    </button>
  );
}
