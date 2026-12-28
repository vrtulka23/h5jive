"""Compare H5Jive dates, calendar-relative epochs and limits with cftime."""
import sys
import cftime
from common import Check, array_check, read_h5jive, summary

FIXTURES = ["named_calendars", "reform_and_timezones", "calendar_date_limits", "invalid_calendars"]


def cases():
    result = []
    for calendar in ["standard", "gregorian", "proleptic_gregorian", "julian", "noleap", "365_day", "all_leap", "366_day", "360_day"]:
        for unit, values in [("days", [-366, -1, 0, 0.5, 59, 60, 365, 366]),
                             ("seconds", [-0.125, 0, 0.123456, 86400.5]),
                             ("hours", [-24, 0, 24.5])]:
            for value in values:
                result.append(dict(group="named_calendars", calendar=calendar,
                                   units=f"{unit} since 2000-01-01 00:00:00", value=value))
        # cftime 1.6.4 silently ignores short-hour offsets. Give that checker
        # equivalent HH:MM syntax, retaining original CF forms for H5Jive.
        for zone, reference_zone in [("Z", "Z"), (" +0", " +00:00"), (" +05:45", " +05:45"), ("-3:30", "-03:30"), (" -6", " -06:00")]:
            for value in [-0.125, 0, 1001]:
                result.append(dict(group="reform_and_timezones", calendar=calendar,
                                   units=f"milliseconds since 2000-03-01T00:00:00{zone}",
                                   reference_units=f"milliseconds since 2000-03-01T00:00:00{reference_zone}", value=value))
    for units, values in [("days since 1582-10-04", [0, 1, 2, -1]),
                          ("seconds since 2000-01-01 00:00:00 +02:30", [-1, 0, 9000]),
                          ("milliseconds since 2001-02-28 23:59:59", [0, 1000, 1001])]:
        for value in values:
            result.append(dict(group="reform_and_timezones", calendar="standard", units=units, value=value))
    for calendar, limit in [("360_day", "2000-02-30"), ("365_day", "2001-03-01"),
                            ("366_day", "2001-02-29"), ("julian", "1900-02-29"),
                            ("standard", "2000-02-29"), ("proleptic_gregorian", "1500-03-01")]:
        result.append(dict(group="calendar_date_limits", calendar=calendar, units="days since 1999-01-01", value=0, limit=limit))
    for calendar in ["unknown", "not_a_calendar", "utc", "tai"]:
        result.append(dict(group="invalid_calendars", calendar=calendar, units="days since 2000-01-01", value=0))
    return result


def verify(actual, plan):
    checks = {name: Check() for name in FIXTURES}
    if len(actual) != len(plan):
        raise ValueError("Calendar reader returned incomplete evidence")
    for i, (case, item) in enumerate(zip(plan, actual)):
        c = checks[case["group"]]
        if case["group"] == "invalid_calendars":
            c.check(f"case {i}: unsupported calendar refused", bool(item.get("error")))
            continue
        date = cftime.num2date(case["value"], case.get("reference_units", case["units"]), calendar=case["calendar"])
        expected = [date.year, date.month, date.day, date.hour, date.minute, date.second + date.microsecond / 1e6]
        array_check(c, f"case {i}: decoded fields", item.get("date", []), expected, rtol=0, atol=1e-6)
        epoch = cftime.date2num(date, "seconds since 1970-01-01", calendar=case["calendar"])
        array_check(c, f"case {i}: calendar-relative epoch", item.get("epoch_seconds", []), epoch, rtol=0, atol=2e-6)
        if "limit" in case:
            year, month, day = map(int, case["limit"].split("-"))
            limit = cftime.datetime(year, month, day, calendar=case["calendar"])
            seconds = cftime.date2num(limit, "seconds since 1970-01-01", calendar=case["calendar"])
            array_check(c, f"case {i}: date-only selection limit", item.get("date_limit", []), seconds, rtol=0, atol=1e-6)
    return checks


def run(reader, directory, _args):
    plan = cases()
    actual = read_h5jive(reader, dict(kind="calendar", cases=plan))["results"]
    return summary("cftime-json", {"python": sys.version.split()[0], "cftime": cftime.__version__}, verify(actual, plan),
                   cases=len(plan), scope="Supported named calendars, AD dates, calendar-relative epoch seconds and date-only limits; no UTC/TAI or leap-second support claim.")
