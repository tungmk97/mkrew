import { redirect } from "next/navigation";
import { cookies } from "next/headers";
import { authenticate } from "@/lib/auth";

export async function POST(request: Request) {
  const formData = await request.formData();
  const session = await authenticate(
    String(formData.get("email")),
    String(formData.get("password")),
  );
  (await cookies()).set("session", session.token, { httpOnly: true, secure: true });
  redirect(String(formData.get("next") ?? "/dashboard"));
}
