"use server";
import { exec } from "node:child_process";

export const convertVideo = async (name: string) => {
  exec(`ffmpeg -i uploads/${name} out.mp4`);
};
