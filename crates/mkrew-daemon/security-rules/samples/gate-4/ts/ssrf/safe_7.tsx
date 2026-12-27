"use client";

import { useQuery } from "@tanstack/react-query";
import axios from "axios";

const api = axios.create({ baseURL: "/api" });

type Member = { id: string; name: string };

export function TeamMembers({ teamId }: { teamId: string }) {
  const { data, error } = useQuery({
    queryKey: ["team", teamId, "members"],
    queryFn: async () => (await api.get<Member[]>(`/teams/${encodeURIComponent(teamId)}/members`)).data,
  });

  if (error) return <p role="alert">Could not load members</p>;
  return (
    <ul>
      {data?.map((member) => (
        <li key={member.id}>{member.name}</li>
      ))}
    </ul>
  );
}
