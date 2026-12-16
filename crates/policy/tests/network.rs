use hostvitals_policy::network::parse;

#[test]
fn a_partial_or_invented_nettop_report_is_refused_not_read_as_empty() {
    for (text, refusal) in [
        ("", "missing nettop header"),
        ("permission denied", "unrecognized nettop byte columns"),
        (
            ",bytes_in,other,\none.1,10,20,\n",
            "unrecognized nettop byte columns",
        ),
        (
            ",bytes_in,bytes_out,\none.1,10,20,\nbroken\n",
            "invalid nettop integer",
        ),
        (
            ",bytes_in,bytes_out,\none.1,10,20,\none.1,10,20,\n",
            "duplicate nettop pid",
        ),
        (
            ",bytes_in,bytes_out,\none.1,18446744073709551616,20,\n",
            "nettop integer overflow",
        ),
        (
            ",bytes_in,bytes_out,\none.1,-1,20,\n",
            "invalid nettop integer",
        ),
        (
            ",bytes_in,bytes_out,\none.1,+1,20,\n",
            "invalid nettop integer",
        ),
        (
            ",bytes_in,bytes_out,\none.1,1 KiB,20,\n",
            "invalid nettop integer",
        ),
        (
            ",bytes_in,bytes_out,\none.1,10,\n",
            "invalid nettop integer",
        ),
        (
            ",bytes_in,bytes_out,\none.4294967296,10,20,\n",
            "invalid nettop pid",
        ),
    ] {
        assert_eq!(parse(text).err(), Some(refusal), "{text:?}");
    }
}
