import axios from "axios";

export default async function handler(req, res) {
  const { webhookUrl, payload } = req.body;
  try {
    const { status } = await axios.post(webhookUrl, payload);
    res.status(200).json({ status });
  } catch (e) {
    res.status(500).json({ error: e.message });
  }
}
