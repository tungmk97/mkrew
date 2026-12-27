"use client";

import { useQuery } from "@tanstack/react-query";
import axios from "axios";
import { useState } from "react";

const api = axios.create({ baseURL: "https://api.example.com" });

export function UserSearch() {
  const [term, setTerm] = useState("");
  const users = useQuery({
    queryKey: ["users", term],
    queryFn: async () => (await api.get<{ id: number; name: string }[]>("/users", { params: { q: term } })).data,
    enabled: term.length > 1,
  });

  return (
    <div>
      <input aria-label="Search users" value={term} onChange={(e) => setTerm(e.target.value)} />
      <ul>{users.data?.map((u) => <li key={u.id}>{u.name}</li>)}</ul>
    </div>
  );
}
