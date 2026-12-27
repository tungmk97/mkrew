"use client";
export default function View() {
  const params = useSearchParams();
  const router = useRouter();
  const pathname = usePathname();
  const next = new URLSearchParams(params);
  next.set("page", "2");
  const go = () => router.replace(`${pathname}?${next.toString()}`);
  return <button onClick={go}>2</button>;
}
