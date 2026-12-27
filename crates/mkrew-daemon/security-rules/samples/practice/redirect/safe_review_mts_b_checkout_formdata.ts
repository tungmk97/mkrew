"use server";
import { redirect } from "next/navigation";
import { stripe } from "@/lib/stripe";
export async function checkout(formData: FormData) {
  const session = await stripe.checkout.sessions.create({ customer: formData.get("customer") as string });
  redirect(session.url!);
}
