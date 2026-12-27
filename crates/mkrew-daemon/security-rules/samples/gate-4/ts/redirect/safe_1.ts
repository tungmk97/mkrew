"use server";

import { redirect } from "next/navigation";
import { cookies } from "next/headers";
import { authenticate } from "@/lib/auth";

const LANDING = { admin: "/admin", member: "/dashboard" } as const;

export async function signIn(formData: FormData) {
  const session = await authenticate(
    String(formData.get("email")),
    String(formData.get("password")),
  );
  (await cookies()).set("session", session.token, { httpOnly: true, secure: true });
  redirect(session.isAdmin ? LANDING.admin : LANDING.member);
}
