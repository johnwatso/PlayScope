FROM python:3.13-slim
ARG VCS_REF=unknown
LABEL org.opencontainers.image.revision=$VCS_REF \
      org.opencontainers.image.title="PlayScope" \
      org.opencontainers.image.description="Gaming and network performance dashboard" \
      org.opencontainers.image.source="https://github.com/johnwatso/PlayScope"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PORT=8080
WORKDIR /app
COPY web/server.py web/regions.py web/region_data.py web/regions.tsv ./
COPY web/static/ ./static/
# Region lists are cached here. A new volume takes on this ownership.
RUN mkdir /data && chown 65532:65532 /data
USER 65532:65532
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/', timeout=3).read()"]
CMD ["python", "server.py"]
