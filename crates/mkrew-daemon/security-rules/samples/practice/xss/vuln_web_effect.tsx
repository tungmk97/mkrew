"use client";
export default function View() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.innerHTML = decodeURIComponent(window.location.hash.slice(1));
  }, []);
  return <div ref={ref} />;
}
