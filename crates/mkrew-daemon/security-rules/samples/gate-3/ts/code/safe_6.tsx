"use client";

import { useEffect, useState } from "react";

export function Countdown({ initial }: { initial: number }) {
  const [seconds, setSeconds] = useState(initial);
  const [label, setLabel] = useState("");

  useEffect(() => {
    setLabel(new URLSearchParams(window.location.search).get("label") ?? "Time left");
    const timer = setInterval(() => setSeconds((s) => Math.max(0, s - 1)), 1000);
    return () => clearInterval(timer);
  }, []);

  return (
    <p>
      {label}: {seconds}s
    </p>
  );
}
