"use client";

import { useQuery } from "@tanstack/react-query";
import axios from "axios";
import { useSearchParams } from "next/navigation";

type FileEntry = { name: string; size: number };

export function FileBrowser() {
  const folder = useSearchParams().get("path") ?? "/";
  const { data = [], isLoading } = useQuery({
    queryKey: ["files", folder],
    queryFn: async () =>
      (await axios.get<FileEntry[]>("/api/files", { params: { path: folder } })).data,
  });

  if (isLoading) return <p>Loading</p>;
  return (
    <ul>
      {data.map((entry) => (
        <li key={entry.name}>{entry.name} ({entry.size} bytes)</li>
      ))}
    </ul>
  );
}
