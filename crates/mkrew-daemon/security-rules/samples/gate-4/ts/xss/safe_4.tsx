"use client";

import { useEffect, useRef } from "react";

export function HashHeading() {
  const ref = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    const section = decodeURIComponent(window.location.hash.slice(1));
    if (ref.current && section) {
      ref.current.textContent = `Section: ${section}`;
    }
  }, []);

  return <h2 ref={ref}>Documentation</h2>;
}
