import { headers } from "next/headers";
export async function getTenant() {
  const host = headers().get("x-forwarded-host");
  const res = await fetch(`http://${host}/api/tenant`);
  return res.json();
}
