"use client";

import { useRouter, useSearchParams } from "next/navigation";

const STEPS = {
  profile: "/onboarding/profile",
  team: "/onboarding/team",
};

export function ConsentButton() {
  const router = useRouter();
  const step = useSearchParams().get("step");

  function accept() {
    localStorage.setItem("consent", "yes");
    router.push(step === "team" ? STEPS.team : STEPS.profile);
  }

  return (
    <button type="button" onClick={accept}>
      I agree
    </button>
  );
}
