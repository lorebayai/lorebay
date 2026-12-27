# The joins a time and a size are worded with.

# A wall time in a zone named for a city, such as "10:02 AM Berlin time".
formats-city-time = { $time } { $city } time
# That zone on its own.
formats-city-zone = { $city } time
# A wall time in UTC, or in a zone known by its offset or abbreviation.
formats-zoned-time = { $time } { $zone }
formats-date-clock = { $date }, { $clock }
formats-clock-on-date = { $clock } on { $date }

formats-gibibytes = { $count } GiB
formats-gigabytes = { $count } GB
formats-kibibytes = { $count } KiB
formats-kilobytes = { $count } KB
formats-mebibytes = { $count } MiB
formats-megabytes = { $count } MB
formats-bytes = { $count } bytes

# A length of time; $count picks the plural and $number is the count as written.
formats-days =
    { $count ->
        [one] { $number } day
       *[other] { $number } days
    }
formats-hours =
    { $count ->
        [one] { $number } hour
       *[other] { $number } hours
    }
formats-minutes =
    { $count ->
        [one] { $number } minute
       *[other] { $number } minutes
    }
formats-seconds =
    { $count ->
        [one] { $number } second
       *[other] { $number } seconds
    }
formats-milliseconds =
    { $count ->
        [one] { $number } millisecond
       *[other] { $number } milliseconds
    }

stored-unknown = The reason is recorded as { $code }.
