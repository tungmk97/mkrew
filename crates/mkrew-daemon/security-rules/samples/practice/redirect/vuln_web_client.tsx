"use client";
export default function View() {
  const params = useSearchParams();
  const router = useRouter();
  const go = () => { window.location.href = params.get("returnUrl") ?? "/"; };
  return <button onClick={go}>Go</button>;
}
