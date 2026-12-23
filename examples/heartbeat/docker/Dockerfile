# A job that runs on a schedule inside a container and reports to a heartbeat monitor.
# Build it in the directory above: docker build -f docker/Dockerfile -t heartbeat-example .
FROM alpine:3.22
RUN apk add --no-cache curl openssl tzdata
COPY bash/heartbeat.sh /usr/local/bin/heartbeat.sh
COPY docker/job.sh /usr/local/bin/job.sh
COPY docker/crontab /etc/crontabs/root
RUN chmod 755 /usr/local/bin/heartbeat.sh /usr/local/bin/job.sh
# The cron daemon of Alpine passes its environment on to the jobs.
CMD ["crond", "-f", "-l", "8"]
