"use client";

import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "next/navigation";

class QueryBuilder {
  private readonly params = new URLSearchParams();

  where(field: string, value: string | null): this {
    if (value) this.params.set(field, value);
    return this;
  }

  build(): string {
    return `/api/orders?${this.params.toString()}`;
  }
}

export function OrderList() {
  const search = useSearchParams();
  const url = new QueryBuilder().where("status", search.get("status")).where("q", search.get("q")).build();
  const orders = useQuery<{ id: string; ref: string }[]>({
    queryKey: ["orders", url],
    queryFn: () => fetch(url).then((res) => res.json()),
  });

  return <ul>{orders.data?.map((o) => <li key={o.id}>{o.ref}</li>)}</ul>;
}
