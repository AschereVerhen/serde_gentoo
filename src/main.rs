use std::fmt::Formatter;
use serde::{Serialize, Deserialize, Serializer, Deserializer};
use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::SerializeSeq;

#[derive(Debug, PartialEq)]
enum Op {
    LessThan,
    LessThanOrEqualTo,
    Equal,
    GreaterThan,
    GreaterThanOrEqualTo,
    Nothing,
}
struct ParseError;
impl Op {
    fn as_str(&self) -> &str {
        match self {
            Op::LessThan => "<",
            Op::LessThanOrEqualTo => "<=",
            Op::Equal => "=",
            Op::GreaterThan => ">",
            Op::GreaterThanOrEqualTo => ">=",
            Op::Nothing => "",
        }
    }
    fn parse(bytes: &[u8]) -> Result<(Self, usize), ParseError> {
        // match str {
        //     "<" => Op::LessThan,
        //     "<=" => Op::LessThanOrEqualTo,
        //     ">" => Op::GreaterThan,
        //     ">=" => Op::GreaterThanOrEqualTo,
        //     "=" => Op::Equal,
        //     _ => Op::Nothing, //This case will be taken by "" AND any other input as if nothing will be there, the str would be alphanumerical:
        //     //For eg: *fo*o/bar baz
        // }
        match bytes[0] {
            b'<' => {
                if bytes.get(1) == Some(&b'=') {
                    Ok((Op::LessThanOrEqualTo, 2))
                } else {
                    Ok((Op::LessThan, 1))
                }
            }
            b'>' => {
                if bytes.get(1) == Some(&b'=') {
                    Ok((Op::GreaterThanOrEqualTo, 2))
                } else {
                    Ok((Op::GreaterThan, 1))
                }
            }
            b'=' => Ok((Op::Equal, 1)),
            b'a'..=b'z' => Ok((Op::Nothing, 0)),
            _ => Err(ParseError),
        }
    }
}
#[derive(Debug)]
struct Line<'a> {
    operator: Op,
    family_name: &'a str,
    package_name: &'a str,
    version: Option<&'a str>, //Will not be present if operator = Op::Nothing
    flags: Vec<&'a str>,
}

impl Line<'_> {
    fn comment() -> Self {
        Self {
            operator: Op::Nothing,
            family_name: "",
            package_name: "",
            version: None,
            flags: vec![],
        }
    }
}

impl<'a> Serialize for Line<'a> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut line = String::new();
        let operator = self.operator.as_str();
        let family_name = self.family_name;
        let package_name = self.package_name;
        let version = self.version;
        let flags = self.flags.as_slice();

        if version.is_some() && operator.is_empty() {
            /*In this case, the line would be something like:
            foo/bar-1.0.0 bazz
            Which is not valid
            But note that if this happens, the logic for the upcoming de-serialize is probably invalid.
            */
            return Err(
                serde::ser::Error::custom("If operator is empty, then version must also be empty.")
            );
        }

        if version.is_none() && ! operator.is_empty() {
            /*
                In this case, the line would be something like:
                >=foo/bar bazz
                which is not valid.
            */

            return Err(serde::ser::Error::custom(
                "If operator is given, then version must be given.",
            ))
        }
        line.push_str(operator);
        line.push_str(family_name);
        line.push('/');
        line.push_str(package_name);
        if let Some(version) = version {
            /*
                In this case, the line would be something like:
                >=foo/bar-1.0.0 bazz. Valid.
                Note that we have already ensured the invariances between operator and version
                So doing this will produce a valid output.
            */
            line.push('-');
            line.push_str(version);
        } else {
            /*
                In this case, the line would be something like:
                foo/bar bazz. Which is valid.
                Note that we have already ensured the invariances between operator and version
                So doing this will produce a valid output.
            */

            () //Return nothing and continue.
        }

        for flag in flags.into_iter() {
            line.push(' ');
            line.push_str(flag);
        }
        return serializer.serialize_str(&line);
    }
}

struct LineOwned {
    operator: Op,
    family_name: String,
    package_name: String,
    version: Option<String>,
    flags: Vec<String>,
}
impl<'a> From<Line<'a>> for LineOwned {
    fn from(line: Line<'a>) -> Self {
        Self {
            operator: line.operator,
            family_name: line.family_name.to_string(),
            package_name: line.package_name.to_string(),
            version: line.version.map(|x| x.to_string()),
            flags: line.flags.iter().map(|x| x.to_string()).collect(),
        }
    }
}

#[derive(Debug)]
struct File<'a> {
    lines: Vec<Line<'a>>
}

impl<'a> Serialize for File<'a> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sq_serialize = serializer.serialize_seq(Some(self.lines.len()))?;
        for line in self.lines.iter() {
            sq_serialize.serialize_element(line)?;
        }
        return sq_serialize.end(); //returns a Result<S::Ok, S::Error>
    }
}

struct LineVisitor;

impl<'de> Visitor<'de> for LineVisitor {
    type Value = Line<'de>;
    fn expecting(&self, formatter: &mut Formatter) -> std::fmt::Result {
        formatter.write_str("A Gentoo line from /etc/portage/package_*.")
    }
    fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E>
    where
        E: Error,
    {
        if v.trim().is_empty() {
            return Ok(Line::comment());
        }
        let chars = v.as_bytes();
        if chars[0] == b'#' {
            return Ok(
                Line::comment()
            )
        };

        if chars.len() < 2 {
            return Err(
                E::custom(
                    "The Line doesnt even contain enough characters. Please fix or comment."
                )
            )
        }

        let operator_chars = &chars[0..=1];
        let (operator, len) = match Op::parse(operator_chars) {
            Ok((op, len)) => (op, len),
            Err(_) => {
                return Err(
                    E::custom(
                        "There is an invalid operator in the file. Please fix it or comment the line."
                    )
                )
            },
        };

        let str_without_op;

        if operator == Op::Nothing {
            str_without_op = v;
        } else {
            str_without_op = &v[len..];
        }

        let v = str_without_op;

        let mut splitted_at_whitespace = v.split_ascii_whitespace();

        let pkg_part = splitted_at_whitespace.next();

        let mut flags: Vec<&str> = Vec::new();

        splitted_at_whitespace.for_each(|x| {
            flags.push(x);
        });

        //If flag is empty; it is valid.
        // But if pkg_part is empty; it is not valid.
        if let None = pkg_part {
            return Err(
                E::custom(
                    "The pkg part must not be empty. Kindly comment the line or remove it."
                )
            );
        }
        let pkg_part = pkg_part.unwrap();
        let mut pkg_splited = pkg_part.split('/');
        let family_name = pkg_splited.next();

        if let None = family_name {
            return Err(
                E::custom(
                    "The line must have a family name, eg * or gui-wm. Kindly fix the line or comment it."
                )
            )
        }
        let family_name = family_name.unwrap();

        let package_name_with_ver = pkg_splited.next();

        if let None = package_name_with_ver {
            return Err(
                E::custom(
                    "The line must have a package name, eg *, rust-rover or rust. Kindly fix the line or comment it."
                )
            )
        }
        let package_name_with_ver = package_name_with_ver.unwrap();
        let (pkg, version) = match package_name_with_ver.rsplit_once('-') {
            Some((pkg, ver)) => (Some(pkg), Some(ver)),
            None => (Some(package_name_with_ver), None)
        };
        if let None = pkg {
            return Err(
                E::custom(
                    "The line must have a package name, eg *, rust-rover or rust. Kindly fix the line or comment it."
                )
            )
        }
        let package_name = pkg.unwrap();
        if version.is_some() && operator == Op::Nothing {
            return Err(
                E::custom(
                    "The line CANNOT have a version if it has no operator. Kindly fix the line or comment it."
                )
            )
        }

        if version.is_none() && operator != Op::Nothing {
            return Err(
                E::custom(
                    "The line must have a version post-fix if it has an operator. Kindly fix the line or comment it."
                )
            )
        }
        return Ok(
            Line {
                operator: operator,
                family_name: family_name,
                package_name: package_name,
                version: version,
                flags: flags
            }
        );
    }
}

impl<'a> Deserialize<'a> for Line<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'a>,
    {
        deserializer.deserialize_str(LineVisitor)
    }
}
struct FileVisitor;
impl<'a> Visitor<'a> for FileVisitor {
    type Value = File<'a>;
    fn expecting(&self, formatter: &mut Formatter) -> std::fmt::Result {
        formatter.write_str("A file from /etc/portage/package_*")
    }
    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'a>,
    {
        let mut lines = Vec::new();
        while let Some(line) = seq.next_element::<Line<'a>>()? {
            lines.push(line);
        }
        Ok(File { lines })
    }
}

impl<'a> Deserialize<'a> for File<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'a>,
    {
        deserializer.deserialize_seq(FileVisitor)
    }
}

fn main() {
    let json = r#"
    [
      ">=dev-lang/rust-1.75.0 llvm clippy",
      "sys-libs/glibc static",
      "=dev-util/rust-rover-1.0.0",
      "dev-lang/rüst"
    ]
    "#;
    let json_comment = "[\"# INVALID LINE\"]";
    let json_none = "[]";
    let file: File = serde_json::from_str(json).unwrap();
    println!("{:#?}", file);
    let file_commented: File = serde_json::from_str(json_comment).unwrap();
    println!("{:#?}", file_commented);

    let file_none: File = serde_json::from_str(json_none).unwrap();
    println!("{:#?}", file_none);
}
