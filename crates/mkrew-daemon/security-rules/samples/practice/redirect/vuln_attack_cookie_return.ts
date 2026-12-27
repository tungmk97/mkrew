import { cookies } from "next/headers";
import { redirect } from "next/navigation";

export async function GET() {
  const store = await cookies();
  redirect(store.get("returnTo")?.value ?? "/");
}
