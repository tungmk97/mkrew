"use client";

import { useMutation } from "@tanstack/react-query";
import axios from "axios";
import { useState } from "react";

export function CommandRunner() {
  const [command, setCommand] = useState("status");
  const exec = useMutation({
    mutationFn: (name: string) => axios.post<{ output: string }>("/api/jobs", { command: name }),
  });

  return (
    <form onSubmit={(e) => { e.preventDefault(); exec.mutate(command); }}>
      <select value={command} onChange={(e) => setCommand(e.target.value)}>
        <option value="status">Status</option>
        <option value="restart">Restart worker</option>
      </select>
      <button type="submit" disabled={exec.isPending}>Run</button>
      <pre>{exec.data?.data.output}</pre>
    </form>
  );
}
