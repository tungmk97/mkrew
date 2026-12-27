"use client";

import { useMutation } from "@tanstack/react-query";
import axios from "axios";

type Checkout = { sessionUrl: string };

export function UpgradeButton({ plan }: { plan: "pro" | "team" }) {
  const checkout = useMutation({
    mutationFn: async () => (await axios.post<Checkout>("/api/checkout", { plan })).data,
    onSuccess: ({ sessionUrl }) => {
      window.location.href = sessionUrl;
    },
  });

  return (
    <button type="button" disabled={checkout.isPending} onClick={() => checkout.mutate()}>
      Upgrade to {plan}
    </button>
  );
}
