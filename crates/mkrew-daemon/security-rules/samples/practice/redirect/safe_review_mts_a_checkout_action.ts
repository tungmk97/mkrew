"use server";
import { redirect } from "next/navigation";
import { stripe } from "@/lib/stripe";
export async function checkout(priceId: string) {
  const session = await stripe.checkout.sessions.create({ line_items: [{ price: priceId, quantity: 1 }], mode: "payment", success_url: "https://a.example.com/ok" });
  redirect(session.url!);
}
