# The joins a time and a size are worded with.

# A wall time in a zone named for a city, such as "10:02 AM Berlin time".
formats-city-time = { $time } { $city } time
# That zone on its own.
formats-city-zone = { $city } time
# A wall time in UTC, or in a zone known by its offset or abbreviation.
formats-zoned-time = { $time } { $zone }
formats-date-clock = { $date }, { $clock }
formats-clock-on-date = { $clock } on { $date }

formats-kilobytes = { $count } KB
formats-mebibytes = { $count } MiB
formats-bytes = { $count } bytes

stored-unknown = The reason is recorded as { $code }.
