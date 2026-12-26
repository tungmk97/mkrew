"use server";
import { headers } from "next/headers";
import { redirect } from "next/navigation";

export async function logout() {
  const h = await headers();
  redirect(h.get("referer") ?? "/");
}
