from fastapi import FastAPI, Form
from fastapi.responses import PlainTextResponse
from jinja2 import Environment

app = FastAPI()
env = Environment()
MAIL = env.from_string("Subject: {{ subject }}\n\n{{ body }}\n\n-- {{ company }}")


@app.post("/mail/preview", response_class=PlainTextResponse)
def preview_mail(subject: str = Form(...), body: str = Form(...)):
    return MAIL.render(subject=subject, body=body, company="Acme")
