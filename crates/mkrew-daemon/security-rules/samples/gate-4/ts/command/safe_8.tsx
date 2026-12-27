"use client";

import { useMutation } from "@tanstack/react-query";
import axios from "axios";
import { useState } from "react";

type Job = { id: string; status: string };

export function CommandQueueForm() {
  const [command, setCommand] = useState<"restart" | "reload">("reload");
  const exec = useMutation({
    mutationFn: async () => (await axios.post<Job>("/api/jobs", { command })).data,
  });

  return (
    <form onSubmit={(event) => { event.preventDefault(); exec.mutate(); }}>
      <select value={command} onChange={(e) => setCommand(e.target.value as "restart" | "reload")}>
        <option value="reload">Reload</option>
        <option value="restart">Restart</option>
      </select>
      <button disabled={exec.isPending}>Run</button>
      {exec.data && <p>Job {exec.data.id}: {exec.data.status}</p>}
    </form>
  );
}
