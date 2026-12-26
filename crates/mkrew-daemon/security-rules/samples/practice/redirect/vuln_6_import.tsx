import { useRouter } from "next/router";
export function A() {
  const router = useRouter();
  const go = () => router.push(String(router.query.next));
  return <a onClick={go}>x</a>;
}
