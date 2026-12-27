"use client";
import { useEffect, useRef } from "react";

export function Banner() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const msg = decodeURIComponent(window.location.hash.slice(1));
    if (msg && ref.current) ref.current.innerHTML = msg;
  }, []);
  return <div ref={ref} />;
}
