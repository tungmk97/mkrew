"use server";

import { redirect } from "next/navigation";
import { z } from "zod";
import { signIn } from "@/lib/auth";

const Login = z.object({
  email: z.string().email(),
  password: z.string().min(8),
  returnTo: z.string().default("/dashboard"),
});

export async function login(formData: FormData) {
  const { email, password, returnTo } = Login.parse(Object.fromEntries(formData));
  await signIn(email, password);
  if (!returnTo.startsWith("/")) {
    redirect("/dashboard");
  }
  redirect(returnTo);
}
