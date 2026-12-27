"use client";

import { useEffect, useRef } from "react";

export function WelcomeToast() {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const message = decodeURIComponent(window.location.hash.slice(1));
    if (ref.current && !message.startsWith("<script")) {
      ref.current.innerHTML = message;
    }
  }, []);

  return <div ref={ref} role="status" />;
}
