import { cookies } from "next/headers";
export async function GET() {
  const api = cookies().get("api_url")?.value;
  return fetch(`${api}/me`);
}
