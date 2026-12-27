import { useRouter } from "next/router";
import { useEffect, useRef } from "react";
export function B() {
  const { query } = useRouter();
  const r = useRef<HTMLDivElement>(null);
  useEffect(() => {
    r.current!.innerHTML = String(query.msg);
  }, [query]);
  return <div ref={r} />;
}
