"use client";

import { useRouter, useSearchParams } from "next/navigation";

export function ConsentButton() {
  const router = useRouter();
  const callback = useSearchParams().get("callback") ?? "/home";

  function accept() {
    localStorage.setItem("consent", "yes");
    if (callback.startsWith("/") || callback.startsWith("https://")) {
      router.push(callback);
    }
  }

  return (
    <button type="button" onClick={accept}>
      I agree
    </button>
  );
}
