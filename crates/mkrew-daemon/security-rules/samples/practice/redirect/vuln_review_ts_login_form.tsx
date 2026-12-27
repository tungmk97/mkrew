"use client";
import { useRouter, useSearchParams } from "next/navigation";
import { signIn } from "@/lib/auth";

export function LoginForm() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const callbackUrl = searchParams.get("callbackUrl") || "/dashboard";
  async function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    await signIn(new FormData(e.currentTarget));
    router.push(callbackUrl);
  }
  return <form onSubmit={onSubmit}><button>Login</button></form>;
}
