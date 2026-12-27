"use client";
export default function View() {
  const params = useSearchParams();
  const router = useRouter();
  const go = () => router.push(`/search?q=${encodeURIComponent(params.get("q") ?? "")}`);
  return <button onClick={go}>Go</button>;
}
