# The guest book for Docker:
#
#     docker build -t guest-book .
#     docker run -p 8080:8080 -v guest-book:/data -e GUEST_BOOK_PASSWORD="corn and oats" guest-book
#
# The first part builds the program, and the second one only has what it needs to run.

FROM ubuntu:24.04 AS build
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates clang curl
RUN curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
WORKDIR /book
COPY guest_book.flowt .
RUN ~/.flowt/bin/flowt build guest_book.flowt

FROM ubuntu:24.04
WORKDIR /book
COPY --from=build /book/guest_book .
COPY pages pages
COPY public public
# The entries and the key of the site are in here, and stay when the program is replaced.
RUN mkdir /data && chown nobody /data
VOLUME /data
USER nobody
EXPOSE 8080
CMD ["./guest_book", "--address", "0.0.0.0:8080", "--data", "/data"]
