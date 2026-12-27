from fastapi import FastAPI, Form
from fastapi.responses import PlainTextResponse
from jinja2 import Environment

app = FastAPI()
env = Environment()


@app.post("/mail/preview", response_class=PlainTextResponse)
def preview_mail(subject: str = Form(...), body: str = Form(...)):
    if len(subject) > 120:
        subject = subject[:120]
    template = env.from_string(body)
    return template.render(subject=subject, company="Acme")
