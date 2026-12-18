FROM python:3.13-slim
ARG VCS_REF=unknown
# Released images say which version they are, so the dashboard can tell when a newer one is out.
ARG VERSION=
LABEL org.opencontainers.image.revision=$VCS_REF \
      org.opencontainers.image.version=$VERSION \
      org.opencontainers.image.title="PlayScope" \
      org.opencontainers.image.description="Gaming and network performance dashboard" \
      org.opencontainers.image.source="https://github.com/johnwatso/PlayScope" \
      dev.orbstack.icon="https://raw.githubusercontent.com/johnwatso/PlayScope/main/web/static/icon-180.png"
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PORT=8080 PLAYSCOPE_VERSION=$VERSION
WORKDIR /app
COPY web/stability.py web/tuning.py web/server.py web/influx.py web/store.py web/auth.py web/insights.py web/enrichment.py web/stutters.py web/recordings.py web/artwork.py web/finals.py web/display.py web/regions.py web/geoip.py web/region_data.py web/regions.tsv ./
COPY web/static/ ./static/
# Region lists are cached here. A new volume takes on this ownership.
RUN mkdir /data && chown 65532:65532 /data
USER 65532:65532
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/', timeout=3).read()"]
CMD ["python", "server.py"]
